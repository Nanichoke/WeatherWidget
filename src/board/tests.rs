use super::art::vista::{Scenery, Snow};
use super::circle::{panel_place, Wheel};
use super::daylight::{city_daylight, daylight, Phase};
use super::*;
use crate::tests::{
    click_events, lato_context, panel_snapshot, panel_texts, place, settings_pass, test_folder,
};
use eframe::emath::GuiRounding as _;
use std::cell::{Cell, RefCell};

mod drawer;
mod snowfall;
mod wheel;

const BOARD: Vec2 = Vec2::new(840.0, 480.0);
const SHORT_BOARD: Vec2 = Vec2::new(840.0, 448.0);
/// The smallest and other sizes made by hand, then the whole work area of a
/// 1920x1080 and of a 2560x1440 monitor at 125 %.
const SIZES: [Vec2; 8] = [
    Vec2::new(WINDOW_MIN_SIZE.0 as f32, WINDOW_MIN_SIZE.1 as f32),
    SHORT_BOARD,
    BOARD,
    Vec2::new(1280.0, 760.0),
    Vec2::new(700.0, 1000.0),
    Vec2::new(1900.0, 430.0),
    Vec2::new(1536.0, 816.0),
    Vec2::new(2048.0, 1104.0),
];
const BOARD_RADIUS: f32 = 22.0;

/// The sky at an hour of a day with sunrise at 6 and sunset at 18 o'clock.
fn sky_at(hour: f64) -> Daylight {
    let midnight = chrono::NaiveDate::from_ymd_opt(2026, 12, 27)
        .unwrap()
        .and_time(chrono::NaiveTime::MIN);
    let time = |hour: f64| midnight + chrono::Duration::seconds((hour * 3600.0).round() as i64);
    daylight(time(hour), time(6.0), time(18.0))
}

fn weather_input(feels_celsius: f64, code: u8) -> SceneInput {
    SceneInput {
        feels_celsius,
        code: Some(code),
        kind: weather_icon_kind(Some(code), ""),
        sun: Daylight::NOON,
        wind_kmh: 5.0,
    }
}

fn scene_at(feels_celsius: f64, code: u8) -> Scene {
    select_scene(&weather_input(feels_celsius, code))
}

#[test]
fn sky_priority_is_snow_fog_wind_then_temperature() {
    let windy = |feels, code| {
        select_scene(&SceneInput {
            wind_kmh: 60.0,
            ..weather_input(feels, code)
        })
    };
    // Snow also wins over a temperature that does not fit it.
    let snow = windy(15.0, 73);
    assert_eq!((snow.sky, snow.climate), (Sky::Snow, Climate::Cold));
    let fog = windy(24.0, 45);
    assert_eq!((fog.sky, fog.climate), (Sky::Fog, Climate::Mild));
    for code in [0, 1, 2, 3] {
        let wind = windy(24.0, code);
        assert_eq!((wind.sky, wind.climate), (Sky::Wind, Climate::Mild));
    }
    // Neither slight rain nor heavy rain is hidden by a strong wind.
    for code in [51, 53, 55, 56, 57, 61, 80] {
        assert_eq!(windy(15.0, code).sky, Sky::Drizzle, "{code}");
    }
    for code in [63, 65, 66, 67, 81, 82] {
        assert_eq!(windy(15.0, code).sky, Sky::Rain, "{code}");
    }
    for code in [95, 96, 99] {
        assert_eq!(windy(15.0, code).sky, Sky::Storm, "{code}");
    }
    assert_eq!(scene_at(24.0, 3).sky, Sky::Cloudy);
    assert_eq!(scene_at(24.0, 0).sky, Sky::Clear);
}

#[test]
fn scene_reads_the_snapshot_in_celsius_and_the_clock_of_the_city() {
    let read = |weather: &WeatherSnapshot| SceneInput::from_weather(weather, weather.updated_at);
    for (celsius, climate) in [
        (-20.0, Climate::Cold),
        (12.0, Climate::Cold),
        (12.1, Climate::Mild),
        (28.0, Climate::Mild),
        (28.1, Climate::Hot),
        (38.0, Climate::Hot),
    ] {
        for fahrenheit in [false, true] {
            let mut weather = panel_snapshot(fahrenheit);
            weather.weather_code = Some(0);
            weather.wind_speed = None;
            weather.apparent_temperature = Some(if fahrenheit {
                celsius * 1.8 + 32.0
            } else {
                celsius
            });
            for (hour, dark) in [(12.0, 0.0), (0.5, 1.0)] {
                set_clock(&mut weather, hour);
                let scene = select_scene(&read(&weather));
                assert_eq!(scene.climate, climate, "{celsius} {fahrenheit}");
                assert_eq!(scene.sun.dark, dark);
            }
            // Older cache: no felt temperature, no code.
            weather.current_temperature = weather.apparent_temperature.take().unwrap();
            weather.weather_code = None;
            weather.is_day = None;
            weather.condition = "Clear".into();
            assert_eq!(select_scene(&read(&weather)).climate, climate);
            for (condition, sky) in [
                ("Rain showers", Sky::Rain),
                ("Thunderstorm", Sky::Storm),
                ("Drizzle", Sky::Drizzle),
                ("Fog", Sky::Fog),
            ] {
                weather.condition = condition.into();
                assert_eq!(sky_for(&read(&weather)), sky);
            }
        }
    }
}

/// The clock gives the light; only the weather chooses the rest.
#[test]
fn night_keeps_the_land_of_the_weather() {
    for (feels, code) in [(2.0, 73), (16.0, 3), (24.0, 1), (31.0, 0), (24.0, 65)] {
        let noon = scene_at(feels, code);
        let night = select_scene(&SceneInput {
            sun: sky_at(23.0),
            ..weather_input(feels, code)
        });
        assert_eq!((night.climate, night.sky), (noon.climate, noon.sky));
        assert_eq!(night.sun, sky_at(23.0));
    }
}

/// The test scenes of the prototype: neither the keys 0 to 4 nor a click where
/// their label was change the picture, and nothing calls itself a prototype.
#[test]
fn nothing_is_left_of_the_prototype() {
    let mut board = Board::new(1.25);
    let before = board.settle().shapes;
    use egui::Key;
    for key in [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4] {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, asked, _) = board.pass(vec![event(true), event(false)]);
        assert_eq!(asked, BoardActions::default());
        assert!(board.settle().shapes == before, "{key:?} changes the board");
    }
    let corner = window(BOARD).left_bottom() + vec2(60.0, -18.0);
    let (actions, asked) = board.click(corner);
    assert!(actions.drag, "the corner moves the window like the rest");
    assert_eq!(asked, BoardActions::default());

    for language in ["vi", "en"] {
        board.settings.language = language.into();
        for panel in [None].into_iter().chain(Tool::ALL.map(Some)) {
            board.view.state.panel = panel;
            for (text, ..) in panel_texts(&board.settle()) {
                let lower = text.to_lowercase();
                for word in ["thử", "test", "prototype"] {
                    assert!(!lower.contains(word), "{panel:?}: {text}");
                }
            }
        }
    }
}

#[test]
fn sun_rises_climbs_and_sets_with_the_clock() {
    let night = sky_at(3.0);
    assert_eq!((night.phase, night.sun), (Phase::Night, None));
    assert_eq!((night.dark, night.glow), (1.0, 0.0));
    let before = sky_at(5.5);
    assert_eq!((before.phase, before.sun), (Phase::Dawn, None));
    assert!(before.dark > 0.4 && before.dark < 0.9 && before.glow > 0.2);
    let sunrise = sky_at(6.0);
    assert_eq!((sunrise.phase, sunrise.sun), (Phase::Dawn, Some(0.0)));
    assert!(sunrise.dark > 0.1 && sunrise.dark < 0.5 && sunrise.glow == 1.0);
    assert_eq!(sky_at(12.0), Daylight::NOON);
    let afternoon = sky_at(15.0);
    assert_eq!((afternoon.phase, afternoon.sun), (Phase::Day, Some(0.75)));
    let sunset = sky_at(18.0);
    assert_eq!((sunset.phase, sunset.sun), (Phase::Dusk, Some(1.0)));
    assert_eq!((sunset.dark, sunset.glow), (sunrise.dark, 1.0));
    let after = sky_at(18.75);
    assert_eq!((after.phase, after.sun), (Phase::Dusk, None));
    assert!(after.dark > 0.6 && after.dark < 1.0 && after.glow > 0.0);
    assert_eq!(sky_at(20.0).phase, Phase::Night);
    // The moon crosses the sky from sunset to sunrise.
    assert_eq!(sky_at(12.0).moon, None);
    assert!((sky_at(18.5).moon.unwrap() - 0.5 / 12.0).abs() < 1e-4);
    assert_eq!(sky_at(0.0).moon, Some(0.5));
    assert!((sky_at(5.0).moon.unwrap() - 11.0 / 12.0).abs() < 1e-4);
}

/// Nothing jumps from one minute to the next, through the whole day.
#[test]
fn light_and_colours_change_smoothly() {
    let look = |minute: i32, code: u8| {
        let sun = sky_at(minute as f64 / 60.0);
        let input = SceneInput {
            sun,
            ..weather_input(24.0, code)
        };
        let scenery = Scenery {
            scene: select_scene(&input),
            snow: Snow::None,
            lights: [None; 2],
        };
        (sun, scenery.sky())
    };
    for code in [0, 3, 65] {
        for minute in 0..24 * 60 {
            let ((sun, sky), (next, next_sky)) = (look(minute, code), look(minute + 1, code));
            assert!((sun.dark - next.dark).abs() < 0.02, "{minute}");
            assert!((sun.glow - next.glow).abs() < 0.03, "{minute}");
            for share in [0.0, 0.1, 0.2, 0.35, 0.46] {
                let (a, b) = (sky.at(share).to_array(), next_sky.at(share).to_array());
                let step = (0..3).map(|part| a[part].abs_diff(b[part])).max();
                assert!(step.unwrap() <= 6, "{code} {minute} {share}: {a:?} {b:?}");
            }
        }
        // Darker and darker from the afternoon into the night.
        let light = |minute| lightness(look(minute, code).1.at(0.1));
        let evening: Vec<_> = (0..8).map(|step| light(16 * 60 + 15 + step * 25)).collect();
        let darker = evening.windows(2).all(|pair| pair[1] < pair[0] + 0.004);
        assert!(darker, "{code}: {evening:?}");
        assert!(evening[7] < evening[0] / 4.0, "{evening:?}");
    }
    // Clouds and rain dim both the day and the night.
    for hour in [12.0, 23.0] {
        let light = |code| {
            let minute = (hour * 60.0) as i32;
            lightness(look(minute, code).1.at(0.1))
        };
        assert!(light(65) < light(0) && light(95) < light(65), "{hour}");
    }
}

/// The same moment is day in one city and night in another, whatever the clock
/// of this PC says.
#[test]
fn sun_follows_the_clock_of_the_selected_city() {
    use chrono::TimeZone;
    let city = |offset: i32, rise: (u32, u32), set: (u32, u32)| {
        let mut weather = panel_snapshot(false);
        weather.utc_offset_seconds = Some(offset);
        for day in &mut weather.daily {
            day.sunrise = day.date.and_hms_opt(rise.0, rise.1, 0);
            day.sunset = day.date.and_hms_opt(set.0, set.1, 0);
        }
        weather
    };
    let hanoi = city(7 * 3600, (6, 33), (17, 22));
    let tokyo = city(9 * 3600, (6, 49), (16, 34));
    let new_york = city(-5 * 3600, (7, 19), (16, 34));
    let utc = |hour, minute| {
        let at = chrono::Utc.with_ymd_and_hms(2026, 12, 27, hour, minute, 0);
        at.unwrap()
    };
    // 15:30 in Hanoi, 17:30 in Tokyo, 3:30 in New York.
    let [a, b, c] = [&hanoi, &tokyo, &new_york].map(|city| city_daylight(city, utc(8, 30)));
    assert_eq!(a.phase, Phase::Day);
    assert!(a.sun.unwrap() > 0.8 && a.dark == 0.0);
    assert_eq!((b.phase, b.sun), (Phase::Dusk, None));
    assert!(b.dark > 0.7);
    assert_eq!((c.phase, c.dark), (Phase::Night, 1.0));
    // 23:49 on the 26th in Hanoi would be yesterday: sunrise in Tokyo is 21:49
    // UTC of the day before.
    let dawn = chrono::Utc
        .with_ymd_and_hms(2026, 12, 26, 21, 49, 0)
        .unwrap();
    assert_eq!(city_daylight(&tokyo, dawn).sun, Some(0.0));
    assert_eq!(city_daylight(&hanoi, dawn).phase, Phase::Night);

    // An older cache has no offset: the forecast began at the city's own hour.
    let mut old = tokyo.clone();
    old.utc_offset_seconds = None;
    old.updated_at = utc(8, 40);
    old.hourly[0].time = chrono::NaiveDate::from_ymd_opt(2026, 12, 27)
        .unwrap()
        .and_hms_opt(17, 0, 0)
        .unwrap();
    let old = |now| city_daylight(&old, now);
    assert_eq!(old(utc(8, 30)), city_daylight(&tokyo, utc(8, 30)));
    // Without any sunrise the day goes from 6 to 18 o'clock.
    let mut bare = hanoi.clone();
    for day in &mut bare.daily {
        (day.sunrise, day.sunset) = (None, None);
    }
    assert_eq!(city_daylight(&bare, utc(5, 0)).sun, Some(0.5));
    bare.daily.clear();
    assert_eq!(city_daylight(&bare, utc(5, 0)).sun, Some(0.5));
}

/// As Open-Meteo reports them: both at midnight when the sun does not rise, a
/// day apart when it does not set.
#[test]
fn polar_days_and_late_sunsets_are_understood() {
    use chrono::TimeZone;
    let city = |length: i64| {
        let mut weather = panel_snapshot(false);
        weather.utc_offset_seconds = Some(0);
        for day in &mut weather.daily {
            day.sunrise = day.date.and_hms_opt(0, 0, 0);
            day.sunset = day.sunrise.map(|at| at + chrono::Duration::hours(length));
        }
        weather
    };
    for hour in [0, 6, 12, 18, 23] {
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 12, 27, hour, 30, 0)
            .unwrap();
        let dark = city_daylight(&city(0), now);
        assert_eq!((dark.phase, dark.dark), (Phase::Night, 1.0));
        assert!(dark.sun.is_none() && dark.moon.is_some());
        let bright = city_daylight(&city(24), now);
        assert_eq!((bright.phase, bright.dark), (Phase::Day, 0.0));
        assert!(bright.sun.is_some() && bright.moon.is_none());
    }
    // Sunset two minutes after midnight belongs to the day before.
    let mut north = city(0);
    for day in &mut north.daily {
        day.sunrise = day.date.and_hms_opt(3, 0, 0);
        day.sunset = (day.date + chrono::Duration::days(1)).and_hms_opt(0, 2, 0);
    }
    let now = chrono::Utc.with_ymd_and_hms(2026, 12, 28, 0, 2, 0).unwrap();
    assert_eq!(city_daylight(&north, now).sun, Some(1.0));
}

fn window(size: Vec2) -> Rect {
    Rect::from_min_size(Pos2::ZERO, size)
}

/// As in the accessibility guidelines.
fn luminance(rgb: [f32; 3]) -> f32 {
    let part = |value: f32| {
        let value = value / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(rgb[0]) + 0.7152 * part(rgb[1]) + 0.0722 * part(rgb[2])
}

/// Of an opaque colour.
fn lightness(color: Color32) -> f32 {
    let [r, g, b, _] = color.to_array().map(f32::from);
    luminance([r, g, b])
}

#[test]
fn overlay_text_is_readable_over_any_scene() {
    // PRIMARY and MUTED of both themes, over snow and over the night sky.
    for (light, inks) in [
        (true, [[24.0, 28.0, 34.0], [82.0, 90.0, 100.0]]),
        (false, [[255.0; 3], [218.0; 3]]),
    ] {
        let cover = scrim(light).to_array().map(f32::from);
        for picture in [[255.0; 3], [20.0, 26.0, 42.0], [134.0, 204.0, 107.0]] {
            let behind: [f32; 3] =
                std::array::from_fn(|part| cover[part] + picture[part] * (1.0 - cover[3] / 255.0));
            for ink in inks {
                let (a, b) = (luminance(behind) + 0.05, luminance(ink) + 0.05);
                let contrast = a.max(b) / a.min(b);
                assert!(contrast >= 4.5, "{light} {picture:?} {ink:?}: {contrast}");
            }
        }
    }
}

fn check_edges(board: &Board, output: egui::FullOutput, place: &str) {
    let mut canvas = Canvas::new(board.size + board.spare(), 1.25);
    // An impossible colour, so that any paint on it shows.
    let empty = [-1.0, -1.0, -1.0, 1.0];
    canvas.pixels.fill(empty);
    canvas.font = egui::ColorImage::filled([1, 1], Color32::WHITE);
    let window = window(board.size);
    let corners = [
        window.left_top(),
        window.right_top(),
        window.left_bottom(),
        window.right_bottom(),
    ]
    .map(|corner| Rect::from_center_size(corner, Vec2::splat(BOARD_RADIUS * 2.0)));
    // The part of the window that a gliding board does not cover.
    let whole = Rect::from_min_size(Pos2::ZERO, board.size + board.spare());
    let clear = [
        whole.with_min_x(window.right() + BOARD_RADIUS),
        whole
            .with_max_x(window.right() + BOARD_RADIUS)
            .with_min_y(window.bottom() + BOARD_RADIUS),
    ];
    let edges = [
        window.center_top(),
        window.center_bottom(),
        window.left_center(),
        window.right_center(),
    ]
    .map(|edge| Rect::from_center_size(edge, Vec2::splat(12.0)));
    let mut vertices = 0;
    for part in board.ctx.tessellate(output.shapes, 1.25) {
        if let egui::epaint::Primitive::Mesh(mesh) = &part.primitive {
            assert!(
                mesh.vertices.iter().all(|vertex| vertex.pos.is_finite()),
                "{place}: a position that is not a number"
            );
            vertices += mesh.vertices.len();
            let regions: Vec<_> = corners
                .iter()
                .chain(&edges)
                .chain(clear.iter().filter(|region| region.is_positive()))
                .map(|region| part.clip_rect.intersect(*region))
                .collect();
            canvas.draw(mesh, &regions);
        }
    }
    let radius = board.radius();
    let inner = window.shrink(radius);
    let (mut outside, mut covered) = (0, 0);
    for y in 0..canvas.size[1] {
        for x in 0..canvas.size[0] {
            let point = pos2(x as f32 + 0.5, y as f32 + 0.5) / 1.25;
            let pixel = canvas.pixels[y * canvas.size[0] + x];
            let in_corner = corners.iter().any(|corner| corner.contains(point));
            if clear.iter().any(|region| region.contains(point)) {
                assert_eq!(pixel, empty, "{place}: paint beside the board at {point:?}");
            }
            if in_corner && board.maximized {
                assert!(pixel[2] > 0.1, "{place}: a hole at {point:?}: {pixel:?}");
                outside += 1;
            } else if in_corner && point.distance(inner.clamp(point)) > radius + 1.2 {
                assert_eq!(
                    pixel, empty,
                    "{place}: paint outside the corner at {point:?}"
                );
                outside += 1;
            }
            if window.contains(point) && edges.iter().any(|edge| edge.contains(point)) {
                assert!(pixel[0] >= 0.0, "{place}: nothing painted at {point:?}");
                // No black band behind the rim: even a stormy night is lighter.
                assert!(pixel[2] > 0.08, "{place}: black at {point:?}: {pixel:?}");
                covered += 1;
            }
        }
    }
    println!("{place}: {vertices} vertices");
    assert!(covered > 200, "{covered}");
    // Shortly before it fills the screen a board has almost no round corners.
    let round = board.maximized || radius > 15.0;
    assert!(outside > 200 || !round, "{outside}");
}

/// The board on its way between its usual size and the whole work area: the
/// scene ends at its round corners in every step, and the rest of the window
/// stays clear.
#[test]
fn gliding_board_has_clean_edges_in_every_step() {
    let full = SIZES[7];
    for (from, to) in [(SIZES[0], full), (BOARD, full), (full, SIZES[3])] {
        let radius = |size: Vec2| if size == full { 0.0 } else { BOARD_RADIUS };
        for share in [0.12, 0.47, 0.9, 0.995] {
            let way = motion::ease_out(share) as f32;
            let mut board = Board::new(1.25);
            board.view.animate = true;
            board.size = from + (to - from) * way;
            // Whole pixels, as `App::main_card` gives them.
            board.size = (board.size * 1.25).round() / 1.25;
            let spare = from.max(to) - board.size;
            board.gliding = Some((spare, egui::lerp(radius(from)..=radius(to), way)));
            board.settle();
            for time in [3.0, 17.4] {
                board.time.set(Some(time));
                let output = board.pass(Vec::new()).2;
                check_edges(&board, output, &format!("{from} {to} {share} {time}"));
            }
        }
    }
}

#[test]
fn styles_of_the_board_fade_into_each_other() {
    let ctx = lato_context(1.25);
    let settings = Settings::default();
    let weather = panel_snapshot(false);
    let (actions, _asked) = mpsc::channel();
    let editors = RefCell::new(BoardEditors::new(actions));
    let pass = |time: f64, circle: bool, motion: bool, events: Vec<egui::Event>| {
        let panel = WeatherPanel {
            settings: &settings,
            snapshot: Some(&weather),
            location: "Hà Nội".into(),
            footer: "Open-Meteo".into(),
            failed: false,
            cities_open: false,
            maximized: false,
            radius: BOARD_RADIUS,
            motion,
            update: None,
            now: weather.updated_at,
        };
        let view = BoardView {
            state: BoardState::default(),
            animate: false,
            notice: false,
        };
        let input = egui::RawInput {
            screen_rect: Some(window(BOARD)),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut seen = Default::default();
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let editors = &mut *editors.borrow_mut();
                    seen = styled_board(ui, &panel, &view, circle, editors, 1.0, true);
                });
        });
        let names: Vec<String> = panel_texts(&output)
            .into_iter()
            .map(|(text, ..)| text)
            .collect();
        // The classic board writes the number on a line of its own.
        let pill = names.iter().any(|text| text.starts_with("Độ ẩm "));
        let strip = names.iter().any(|text| text == "Hôm nay");
        let (panel, asked): (PanelActions, BoardActions) = seen;
        (pill, strip, panel, asked, output)
    };
    let shown = |time, circle, motion| {
        let (pill, strip, ..) = pass(time, circle, motion, Vec::new());
        (pill, strip)
    };
    for time in [1.0, 1.1] {
        assert_eq!(shown(time, true, true), (true, false));
    }
    // Both are there on the way, then only the new one.
    pass(1.2, false, true, Vec::new());
    assert_eq!(shown(1.24, false, true), (true, true));
    // The ring below takes no clicks any more.
    let wheel = Wheel::new(window(BOARD));
    let sector = wheel.center - vec2(0.0, wheel.radius * 0.7);
    for (step, event) in click_events(sector).into_iter().enumerate() {
        let (.., asked, _) = pass(1.25 + step as f64 * 0.001, false, true, vec![event]);
        assert_eq!(asked, BoardActions::default());
    }
    for time in [1.5, 1.6] {
        assert_eq!(shown(time, false, true), (false, true));
    }
    // The classic board stands still, so nothing asks for frames any more.
    for step in 0..10 {
        pass(1.7 + step as f64 * 0.1, false, true, Vec::new());
    }
    let output = pass(3.0, false, true, Vec::new()).4;
    let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(delay > Duration::from_secs(1), "{delay:?}");
    // Back and forth in the middle of the way.
    pass(3.1, true, true, Vec::new());
    assert_eq!(shown(3.15, true, true), (true, true));
    pass(3.16, false, true, Vec::new());
    assert_eq!(shown(3.6, false, true), (false, true));
    // At once with less motion.
    assert_eq!(shown(3.7, true, false), (true, false));
}

struct Board {
    settings: Settings,
    snapshot: Option<WeatherSnapshot>,
    view: BoardView,
    size: Vec2,
    /// On its way to another size: how much larger its window is, and the
    /// rounding of that moment.
    gliding: Option<(Vec2, f32)>,
    maximized: bool,
    /// Draw the classic board instead.
    classic: bool,
    ctx: egui::Context,
    /// Seconds, for a scene that moves.
    time: Cell<Option<f64>>,
    location: String,
    footer: String,
    update: Option<(update::Version, bool)>,
    editors: RefCell<BoardEditors>,
    /// What the panels asked the app to do.
    asked: Receiver<SettingsAction>,
}

impl Board {
    fn new(scale: f32) -> Self {
        let (actions, asked) = mpsc::channel();
        let mut settings = Settings {
            city: "Hanoi".into(),
            ..Settings::default()
        };
        for (name, latitude) in [("Hanoi", 21.0), ("Tokyo", 35.7), ("Paris", 48.9)] {
            settings.cities.push(SavedCity {
                city: name.into(),
                country: String::new(),
                region: String::new(),
                latitude: Some(latitude),
                longitude: Some(100.0),
                timezone: "auto".into(),
                place_id: None,
                names: None,
            });
        }
        settings.latitude = Some(21.0);
        settings.longitude = Some(100.0);
        Self {
            settings,
            snapshot: Some(panel_snapshot(false)),
            view: BoardView {
                state: BoardState::default(),
                animate: false,
                notice: false,
            },
            size: BOARD,
            gliding: None,
            maximized: false,
            classic: false,
            ctx: lato_context(scale),
            time: Cell::new(None),
            location: "Thành phố Hồ Chí Minh".into(),
            footer: "Cập nhật 2026-12-27 20:20 • Open-Meteo".into(),
            update: None,
            editors: RefCell::new(BoardEditors::new(actions)),
            asked,
        }
    }

    fn pass(&self, events: Vec<egui::Event>) -> (PanelActions, BoardActions, egui::FullOutput) {
        let panel = WeatherPanel {
            settings: &self.settings,
            snapshot: self.snapshot.as_ref(),
            location: self.location.clone(),
            footer: self.footer.clone(),
            failed: false,
            cities_open: false,
            maximized: self.maximized,
            radius: self.radius(),
            motion: self.view.animate,
            update: self.update,
            now: self
                .snapshot
                .as_ref()
                .map_or_else(chrono::Utc::now, |weather| weather.updated_at),
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size + self.spare())),
            time: self.time.get(),
            events,
            ..Default::default()
        };
        let editors = &mut *self.editors.borrow_mut();
        // As the app does before it draws.
        editors.sync(self.view.state.panel, &self.settings, || false);
        let mut seen = Default::default();
        let output = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    apply_liquid_glass_visuals(ui);
                    if self.classic {
                        let radius = board_radius(self.maximized);
                        paint_liquid_glass(ui.painter(), ui.max_rect(), radius, 1.0, true);
                        seen =
                            crate::board::drawer::board(ui, &panel, self.view.state, editors, 1.0);
                        return;
                    }
                    let area = window(self.size);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        ui.set_clip_rect(area);
                        seen = circle::board(ui, &panel, &self.view, editors, 1.0, true);
                    });
                });
        });
        (seen.0, seen.1, output)
    }

    fn radius(&self) -> f32 {
        self.gliding
            .map_or(board_radius(self.maximized), |(_, radius)| radius)
    }

    fn spare(&self) -> Vec2 {
        self.gliding.map_or(Vec2::ZERO, |(spare, _)| spare)
    }

    /// Scale and scroll areas settle in the first passes.
    fn settle(&self) -> egui::FullOutput {
        for _ in 0..4 {
            self.pass(Vec::new());
        }
        self.pass(Vec::new()).2
    }

    fn click(&self, point: Pos2) -> (PanelActions, BoardActions) {
        self.settle();
        let (mut panel, mut asked) = (PanelActions::default(), BoardActions::default());
        for event in click_events(point) {
            let (now, now_asked, _) = self.pass(vec![event]);
            panel.drag |= now.drag;
            panel.open_settings |= now.open_settings;
            panel.close |= now.close;
            panel.maximize |= now.maximize;
            asked.tool = asked.tool.or(now_asked.tool);
            asked.city = asked.city.or(now_asked.city);
            asked.close_panel |= now_asked.close_panel;
        }
        (panel, asked)
    }
}

/// Let it be `hour` in the city, which has sunrise at 6 and sunset at 18, and
/// let the weather be from this moment.
fn set_clock(weather: &mut WeatherSnapshot, hour: f64) {
    const OFFSET: i32 = 7 * 3600;
    let day = weather.daily.first().map_or_else(
        || chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
        |day| day.date,
    );
    for day in &mut weather.daily {
        day.sunrise = day.date.and_hms_opt(6, 0, 0);
        day.sunset = day.date.and_hms_opt(18, 0, 0);
    }
    let seconds = (hour * 3600.0).round() as i64 - OFFSET as i64;
    let local = day.and_time(chrono::NaiveTime::MIN) + chrono::Duration::seconds(seconds);
    weather.utc_offset_seconds = Some(OFFSET);
    weather.updated_at = local.and_utc();
}

#[test]
fn tools_toggle_one_panel() {
    let mut state = BoardState::default();
    state.toggle(Tool::Hourly);
    assert_eq!(state.panel, Some(Tool::Hourly));
    state.toggle(Tool::Cities);
    assert_eq!(state.panel, Some(Tool::Cities));
    state.toggle(Tool::Cities);
    assert_eq!(state.panel, None);
}

#[test]
fn side_panel_closes_and_picks_cities() {
    let mut board = Board::new(1.25);
    for tool in Tool::ALL {
        board.view.state.panel = Some(tool);
        for snapshot in [None, Some(panel_snapshot(false))] {
            board.snapshot = snapshot;
            let panel = panel_place(window(board.size), tool);
            let (actions, asked) = board.click(panel.right_top() + vec2(-27.0, 24.0));
            assert!(asked.close_panel && asked.tool.is_none(), "{tool:?}");
            assert!(!actions.close && !actions.drag);
            // Nothing in the panel moves the window.
            assert!(!board.click(panel.center()).0.drag);
            assert!(!board.click(panel.left_bottom() + vec2(4.0, -4.0)).0.drag);
        }
    }
    board.view.state.panel = Some(Tool::Cities);
    let texts = panel_texts(&board.settle());
    let find = |label: &str| {
        texts
            .iter()
            .find(|(text, ..)| text.contains(label))
            .unwrap_or_else(|| panic!("{label}"))
            .1
            .center()
    };
    assert_eq!(board.click(find("Tokyo")).1.city, Some(1));
    assert_eq!(board.click(find("Paris")).1.city, Some(2));
}

/// Visible texts of the open panel.
fn side_texts(board: &Board, output: &egui::FullOutput) -> Vec<(String, Rect)> {
    let tool = board.view.state.panel.expect("an open panel");
    let panel = panel_place(window(board.size), tool);
    panel_texts(output)
        .into_iter()
        .map(|(text, rect, clip)| (text, rect.intersect(clip)))
        .filter(|(_, rect)| panel.contains_rect(*rect))
        .collect()
}

fn find_text(texts: &[(String, Rect)], label: &str) -> Pos2 {
    let found = texts.iter().find(|(text, _)| text.contains(label));
    found
        .unwrap_or_else(|| panic!("no '{label}' in {texts:?}"))
        .1
        .center()
}

fn osaka() -> weather::CityResult {
    weather::CityResult {
        id: Some(1853909),
        name: "Osaka".into(),
        region: Some("Osaka Prefecture".into()),
        country: Some("Nhật Bản".into()),
        latitude: 34.69,
        longitude: 135.5,
        timezone: Some("Asia/Tokyo".into()),
    }
}

/// A typed name becomes a search, a result a new city, and the cross removes
/// one: all of it without the Settings panel.
#[test]
fn cities_panel_searches_adds_and_removes() {
    let mut board = Board::new(1.25);
    board.view.state.panel = Some(Tool::Cities);
    let texts = side_texts(&board, &board.settle());
    for label in ["Thành phố", "Dùng vị trí của tôi", "Đã lưu", "lưu ngay"] {
        find_text(&texts, label);
    }
    assert!(!texts.iter().any(|(text, _)| text.contains("Cài đặt")));

    board.click(find_text(&texts, "Tìm để thêm"));
    assert!(board.ctx.memory(|memory| memory.focused().is_some()));
    board.pass(vec![egui::Event::Text("Osaka 1".into())]);
    assert_eq!(board.editors.borrow().cities.search_query, "Osaka 1");
    assert!(board.asked.try_recv().is_err(), "waits for the last key");
    std::thread::sleep(Duration::from_millis(400));
    board.pass(Vec::new());
    let Ok(SettingsAction::SearchCities {
        place: EditorPlace::Cities,
        query,
        generation,
        language,
    }) = board.asked.try_recv()
    else {
        panic!("no search");
    };
    assert_eq!((query.as_str(), language.as_str()), ("Osaka 1", "vi"));

    // A late answer to an older search changes nothing.
    let finish = |generation| {
        let editor = &mut board.editors.borrow_mut().cities;
        editor.search_finished(generation, Ok(vec![osaka()]));
        editor.results.len()
    };
    assert_eq!(finish(generation.wrapping_sub(1)), 0);
    assert_eq!(finish(generation), 1);
    let texts = side_texts(&board, &board.settle());
    // Results and saved cities are there together.
    find_text(&texts, "Tokyo");
    board.click(find_text(&texts, "Osaka, Osaka Prefecture, Nhật Bản"));
    let Ok(SettingsAction::AddCity(city)) = board.asked.try_recv() else {
        panic!("nothing added");
    };
    assert_eq!((city.city.as_str(), city.latitude), ("Osaka", Some(34.69)));
    assert!(board.asked.try_recv().is_err());

    // The cross in the row of Tokyo, not the one of the panel.
    let panel = panel_place(window(board.size), Tool::Cities);
    let cross = |board: &Board, label: &str| {
        let texts = side_texts(board, &board.settle());
        pos2(panel.right() - 34.0, find_text(&texts, label).y)
    };
    let (_, asked) = board.click(cross(&board, "Tokyo"));
    assert_eq!(asked, BoardActions::default());
    let Ok(SettingsAction::RemoveCity(city)) = board.asked.try_recv() else {
        panic!("nothing removed");
    };
    assert_eq!(city.city, "Tokyo");
    // The last one has no working cross.
    board.settings.cities.truncate(1);
    board.click(cross(&board, "Hà Nội"));
    assert!(board.asked.try_recv().is_err());

    // Closing the panel gives the keyboard back.
    board.view.state.panel = None;
    board.pass(Vec::new());
    board.pass(Vec::new());
    assert!(board.ctx.memory(|memory| memory.focused().is_none()));
}

#[test]
fn long_lists_share_the_cities_panel() {
    assert_eq!(share_height(200.0, [60.0, 90.0]), [60.0, 140.0]);
    assert_eq!(share_height(200.0, [500.0, 90.0]), [110.0, 90.0]);
    assert_eq!(share_height(200.0, [500.0, 500.0]), [100.0, 100.0]);
    assert_eq!(share_height(200.0, [30.0, 500.0]), [30.0, 170.0]);
    assert_eq!(share_height(-5.0, [30.0, 30.0]), [0.0, 0.0]);

    for scale in [1.0, 1.25, 1.5] {
        for size in [BOARD, SHORT_BOARD] {
            let mut board = Board::new(scale);
            board.size = size;
            board.view.state.panel = Some(Tool::Cities);
            for index in 0..30 {
                let name = format!("Thành phố rất dài số {index}");
                let city = place(&name, "Việt Nam và nữa", Some((index as f64, 0.0)));
                board.settings.cities.push(city);
            }
            board.settle();
            let last = board.settings.cities.len() - 1;
            {
                let editor = &mut board.editors.borrow_mut().cities;
                editor.results = vec![osaka(); 10];
                editor.reveal_city = Some(last);
            }
            for _ in 0..60 {
                board.pass(Vec::new());
            }
            let output = board.settle();
            let texts = side_texts(&board, &output);
            let count = |label: &str| {
                let rows = texts.iter().filter(|(text, _)| text.contains(label));
                rows.count()
            };
            assert!(count("Osaka") >= 2, "{scale} {size:?} {texts:?}");
            assert!(count(" số ") >= 2, "{scale} {size:?} {texts:?}");
            // The new city was scrolled into view.
            find_text(&texts, "số 29");
            let saved = find_text(&texts, "Đã lưu").y;
            for (text, rect) in &texts {
                assert!(!text.contains("Osaka") || rect.bottom() < saved);
                assert!(!text.contains(" số ") || rect.top() > saved);
            }
        }
    }
}

#[test]
fn settings_panel_has_every_setting_but_no_places() {
    for scale in [1.0, 1.25, 1.5] {
        for (language, title, startup, save) in [
            ("vi", "Cài đặt", "Khởi động cùng Windows", "Lưu"),
            ("en", "Settings", "Start with Windows", "Save"),
        ] {
            let mut board = Board::new(scale);
            board.settings.language = language.into();
            board.settings.theme = "dark".into();
            board.view.state.panel = Some(Tool::Settings);
            let output = board.settle();
            let texts = side_texts(&board, &output);
            for label in [title, "Tiếng Việt", "English", "°C", "°F", startup, save] {
                find_text(&texts, label);
            }
            for place in ["Hanoi", "Tokyo", "vị trí", "location", "Tìm", "Search"] {
                assert!(!texts.iter().any(|(text, _)| text.contains(place)));
            }
            // Every label stays on one line inside its button.
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    assert_eq!(text.galley.rows.len(), 1, "{:?}", text.galley.text());
                }
            }
            let panel = panel_place(window(board.size), Tool::Settings);
            for (_, rect) in &texts {
                assert!(panel.shrink(8.0).contains_rect(*rect), "{texts:?}");
            }

            let exact = |label: &str| {
                let found = texts.iter().find(|(text, _)| text == label);
                found.unwrap_or_else(|| panic!("{label}")).1.center()
            };
            let (light, classic) = if language == "vi" {
                ("Sáng", "Cổ điển")
            } else {
                ("Light", "Classic")
            };
            for label in ["°F", light, classic, startup, save] {
                let (_, asked) = board.click(exact(label));
                assert_eq!(asked, BoardActions::default(), "{label}");
            }
            let Ok(SettingsAction::Save(draft)) = board.asked.try_recv() else {
                panic!("nothing saved");
            };
            assert_eq!(draft.temperature_unit, "fahrenheit");
            assert_eq!(
                (draft.theme.as_str(), draft.language.as_str()),
                ("light", language)
            );
            assert_eq!(draft.board_style, "classic");
            assert!(draft.start_with_windows);

            // Closing drops what was not saved.
            board.view.state.panel = Some(Tool::Hourly);
            board.settle();
            assert!(!board.editors.borrow().settings.open);
            board.view.state.panel = Some(Tool::Settings);
            board.settle();
            let editor = &board.editors.borrow().settings;
            assert_eq!(editor.draft.temperature_unit, "celsius");
            assert_eq!(editor.draft.board_style, "circle");
        }
    }
}

/// A panel on its way out is a picture: it takes no clicks.
#[test]
fn leaving_panels_take_no_input() {
    let mut board = Board::new(1.25);
    board.view.animate = true;
    board.view.state.panel = Some(Tool::Settings);
    for time in [1.0, 1.5, 2.0] {
        board.time.set(Some(time));
        board.pass(Vec::new());
    }
    let texts = side_texts(&board, &board.pass(Vec::new()).2);
    let point = find_text(&texts, "°F");
    board.view.state.panel = None;
    for (step, event) in click_events(point).into_iter().enumerate() {
        board.time.set(Some(2.001 + step as f64 * 0.001));
        board.pass(vec![event]);
    }
    let editor = &board.editors.borrow().settings;
    assert_eq!(editor.draft.temperature_unit, "celsius");
}

// ---------------------------------------------------------------------------
// The app behind the panels, without its window
// ---------------------------------------------------------------------------

/// Fields are dropped in order: the app still writes to its log on the way out.
struct TestApp {
    app: App,
    ctx: egui::Context,
    folder: TestFolder,
}

struct TestFolder(PathBuf);

impl TestApp {
    fn new(name: &str, style: &str) -> Self {
        let folder = test_folder(name);
        let mut settings = Settings {
            board_style: style.into(),
            ..Settings::default()
        };
        settings.set_city_list(CityList {
            cities: vec![
                place("Hà Nội", "Việt Nam", Some((21.02, 105.84))),
                place("Tokyo", "Nhật Bản", Some((35.69, 139.69))),
            ],
            active: 0,
        });
        let paths = AppPaths {
            settings: folder.join("settings.toml"),
            place: folder.join("window.toml"),
            cache: folder.join("cache.json"),
            log: folder.join("app.log"),
            updates: folder.join("updates"),
        };
        save_settings_file(&paths.settings, &settings).unwrap();
        for city in &settings.cities {
            let mut weather = panel_snapshot(false);
            weather.city = city.city.clone();
            weather.requested_city = city.city.clone();
            weather.requested_country = city.country.clone();
            weather.requested_latitude = city.latitude;
            weather.requested_longitude = city.longitude;
            weather.current_temperature = city.latitude.unwrap().round();
            save_cache(&city_cache_path(&paths.cache, city), &weather).unwrap();
        }
        let load = Settings::load(&paths.settings);
        let mut app = App::assemble(paths, load.settings, load.modified, load.warning);
        app.visible = true;
        Self {
            app,
            ctx: egui::Context::default(),
            folder: TestFolder(folder),
        }
    }

    /// The part of a frame before the drawing.
    fn frame(&mut self) {
        self.app.process_commands(&self.ctx);
        self.app.process_settings_actions(&self.ctx);
        self.app.process_settings_events(&self.ctx);
        self.app.sync_board_editors();
    }

    fn ask(&mut self, action: SettingsAction) {
        self.app.board_editors.actions.send(action).unwrap();
        self.frame();
    }

    fn saved(&self) -> Settings {
        Settings::load(&self.app.settings_path).settings
    }

    fn cities(&self) -> Vec<String> {
        // What is shown is what is saved.
        assert_eq!(self.saved(), self.app.settings);
        let cities = &self.app.settings.cities;
        cities.iter().map(|city| city.city.clone()).collect()
    }

    fn temperature(&self) -> Option<f64> {
        let weather = self.app.snapshot.as_ref();
        weather.map(|weather| weather.current_temperature)
    }

    fn cache_exists(&self, city: &SavedCity) -> bool {
        city_cache_path(&self.app.cache_path, city).exists()
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn settings_open_in_both_boards() {
    let ctx = egui::Context::default();
    for style in ["circle", "classic"] {
        let mut test = TestApp::new(&format!("{style}-settings"), style);
        let circle = style == "circle";
        // The gear opens and closes them; the other tools are in the circle only.
        let cities = circle.then_some(Tool::Cities);
        for (tool, panel) in [
            (Tool::Settings, Some(Tool::Settings)),
            (Tool::Settings, None),
            (Tool::Settings, Some(Tool::Settings)),
            (Tool::Cities, cities),
            (Tool::Settings, Some(Tool::Settings)),
        ] {
            test.app.toggle_board_panel(&ctx, tool);
            test.frame();
            assert_eq!(test.app.tools.panel, panel, "{style}");
            let editors = &test.app.board_editors;
            assert_eq!(editors.settings.open, panel == Some(Tool::Settings));
            assert_eq!(editors.cities.open, panel == Some(Tool::Cities));
        }
        // Esc closes the panel first, then leaves the full size, then the board.
        test.app.set_maximized(&ctx, true);
        assert!(test.app.escape_inside_board(&ctx));
        assert!(test.app.tools.panel.is_none() && test.app.maximized);
        assert!(test.app.escape_inside_board(&ctx));
        assert!(!test.app.maximized);
        assert!(!test.app.escape_inside_board(&ctx));
        // The tray menu opens them, and does not close them again.
        for visible in [false, true] {
            test.app.visible = visible;
            test.app.command_tx.send(AppCommand::OpenSettings).unwrap();
            test.frame();
            assert!(test.app.visible && test.app.board_editors.settings.open);
            assert_eq!(test.app.tools.panel, Some(Tool::Settings));
            assert_eq!(test.app.circle_board(), circle);
        }
        // Hiding the board closes them.
        test.app.set_window_visible(&ctx, false);
        test.frame();
        assert!(!test.app.board_editors.settings.open);
    }
}

/// The rectangle of the main window in the test app, in points.
fn main_rect(test: &TestApp) -> [f64; 4] {
    let (position, size) = (test.app.main_position, test.app.main_size);
    [position.0, position.1, size.0, size.1]
}

#[test]
fn maximizing_never_changes_the_remembered_size_and_place() {
    let mut test = TestApp::new("board-window", "circle");
    let ctx = test.ctx.clone();
    test.app.set_window_visible(&ctx, true);
    let work = test.app.main_home(&ctx).work_area;
    let whole = [work.0, work.1, work.2 - work.0, work.3 - work.1];
    // At first: the usual size in the middle.
    let usual = main_rect(&test);
    assert_eq!((usual[2], usual[3]), flyout_size(work));
    assert_eq!(
        (usual[0], usual[1]),
        centered_position(work, flyout_size(work))
    );
    test.app.set_maximized(&ctx, true);
    assert_eq!(main_rect(&test), whole);
    test.app.set_maximized(&ctx, false);
    assert_eq!(main_rect(&test), usual);
    assert_eq!(test.app.main_place, BoardPlace::default());

    // Sized by hand: from now on that is its size.
    let (left, top) = (work.0 as i32 + 30, work.1 as i32 + 20);
    test.app
        .main_dropped(&ctx, [left, top, left + 760, top + 450], true);
    let chosen = [left as f64, top as f64, 760.0, 450.0];
    assert_eq!(main_rect(&test), chosen);
    // Only moved: the size stays.
    test.app
        .main_dropped(&ctx, [left + 5, top, left + 765, top + 450], false);
    let chosen = [chosen[0] + 5.0, chosen[1], chosen[2], chosen[3]];
    let place = test.app.main_place;
    assert_eq!(place.size, Some((760.0, 450.0)));
    assert_eq!(BoardPlace::load(&test.app.place_path), place);

    // Maximized, hidden, shown, minimized and restored: still maximized.
    test.app.set_maximized(&ctx, true);
    test.app
        .main_dropped(&ctx, [left, top, left + 700, top + 420], true);
    assert_eq!(main_rect(&test), whole);
    test.app.set_window_visible(&ctx, false);
    test.app.set_window_visible(&ctx, true);
    assert_eq!(main_rect(&test), whole);
    test.app.minimized = true;
    test.app.sync_minimized(&ctx);
    assert!(test.app.main_on_screen() && test.app.maximized);
    assert_eq!(main_rect(&test), whole);

    // Esc: first the side panel, then the maximized size, then the board.
    test.app.tools.panel = Some(Tool::Hourly);
    assert!(test.app.escape_inside_board(&ctx));
    assert!(test.app.tools.panel.is_none() && test.app.maximized);
    assert!(test.app.escape_inside_board(&ctx));
    assert!(!test.app.maximized && test.app.visible);
    assert_eq!(main_rect(&test), chosen);
    assert!(!test.app.escape_inside_board(&ctx));

    // Closed and opened again, and after a restart: the same size and place.
    test.app.set_window_visible(&ctx, false);
    test.app.set_window_visible(&ctx, true);
    assert_eq!(main_rect(&test), chosen);
    assert_eq!(test.app.main_place, place);
    let folder = &test.folder.0;
    let paths = AppPaths {
        settings: folder.join("settings.toml"),
        place: folder.join("window.toml"),
        cache: folder.join("cache.json"),
        log: folder.join("app.log"),
        updates: folder.join("updates"),
    };
    let load = Settings::load(&paths.settings);
    let mut again = App::assemble(paths, load.settings, load.modified, load.warning);
    again.set_window_visible(&ctx, true);
    assert!(!again.maximized);
    assert_eq!((again.main_position, again.main_size), {
        ((chosen[0], chosen[1]), (chosen[2], chosen[3]))
    });

    // A monitor that is gone, or a size that no longer fits: back on screen.
    for (corner, size) in [
        ((90_000.0, -70_000.0), Some((760.0, 450.0))),
        ((-90_000.0, 70_000.0), Some((9_000.0, 9_000.0))),
        ((100.0, 100.0), Some((10.0, 10.0))),
        ((50_000.0, 50_000.0), None),
    ] {
        again.main_place = BoardPlace {
            corner: Some(corner),
            size,
        };
        again.set_window_visible(&ctx, true);
        let work = again.main_home(&ctx).work_area;
        let ((x, y), (width, height)) = (again.main_position, again.main_size);
        assert!(x >= work.0 && y >= work.1);
        assert!(x + width <= work.2 && y + height <= work.3);
        assert!(width >= WINDOW_MIN_SIZE.0.min(work.2 - work.0));
        assert!(height >= WINDOW_MIN_SIZE.1.min(work.3 - work.1));
    }
}

#[test]
fn maximized_board_offers_the_way_back() {
    for classic in [false, true] {
        let mut board = Board::new(1.25);
        board.classic = classic;
        for (maximized, size) in [(false, SIZES[0]), (false, BOARD), (true, SIZES[7])] {
            board.maximized = maximized;
            board.size = size;
            // Settings, minimize, maximize, close.
            let step = ROUND_BUTTON_SIZE + ROUND_BUTTON_GAP;
            let header = panel_layout(window(size)).header;
            let place = header.right_center() - vec2(ROUND_BUTTON_SIZE / 2.0 + step, 0.0);
            let (actions, _) = board.click(place);
            let only = PanelActions {
                maximize: true,
                ..PanelActions::default()
            };
            assert_eq!(actions, only, "{classic} {size:?}");
        }
    }
}

#[test]
fn saving_in_the_panel_keeps_the_cities() {
    let mut test = TestApp::new("board-save", "circle");
    let ctx = test.ctx.clone();
    test.app.toggle_board_panel(&ctx, Tool::Settings);
    test.frame();
    let mut draft = test.app.board_editors.settings.draft.clone();
    // A city added after the panel was opened is not lost.
    test.ask(SettingsAction::AddCity(SavedCity::from_search(&osaka())));
    draft.language = "en".into();
    draft.theme = "light".into();
    draft.board_style = "classic".into();
    test.ask(SettingsAction::Save(draft));
    assert_eq!(test.cities(), ["Hà Nội", "Tokyo", "Osaka"]);
    let saved = test.saved();
    assert_eq!(
        (saved.language.as_str(), saved.theme.as_str()),
        ("en", "light")
    );
    assert_eq!(saved.board_style, "classic");
    assert_eq!(test.app.tools.panel, None);
    assert!(!test.app.circle_board());

    // Without any city the other settings can still be saved.
    let mut test = TestApp::new("board-save-empty", "circle");
    test.app.settings = Settings::default();
    save_settings_file(&test.app.settings_path, &test.app.settings).unwrap();
    let mut draft = SettingsDraft::of(&test.app.settings, startup_enabled());
    draft.temperature_unit = "fahrenheit".into();
    test.ask(SettingsAction::Save(draft));
    assert_eq!(test.saved().temperature_unit, "fahrenheit");
    assert!(!test.app.board_editors.settings.status_is_error);
}

#[test]
fn city_changes_in_the_panel_are_saved_at_once() {
    let mut test = TestApp::new("board-cities", "circle");
    let ctx = test.ctx.clone();
    test.app.toggle_board_panel(&ctx, Tool::Cities);
    test.frame();
    assert_eq!(test.temperature(), Some(21.0));

    let osaka = SavedCity::from_search(&osaka());
    test.ask(SettingsAction::AddCity(osaka.clone()));
    assert_eq!(test.cities(), ["Hà Nội", "Tokyo", "Osaka"]);
    let status = test.app.board_editors.cities.status.clone();
    assert!(status.starts_with("Đã thêm Osaka"), "{status}");
    // The shown city stays, and so does its weather.
    assert_eq!(test.app.settings.city, "Hà Nội");
    assert_eq!(test.temperature(), Some(21.0));
    assert!(!test.app.refresh_in_flight);
    // The same place again, under another name.
    let again = SavedCity {
        city: "Ōsaka".into(),
        ..osaka.clone()
    };
    test.ask(SettingsAction::AddCity(again));
    assert_eq!(test.cities().len(), 3);
    assert!(test.app.board_editors.cities.status_is_error);

    let tokyo = test.app.settings.cities[1].clone();
    test.app.select_city(&ctx, &tokyo);
    test.frame();
    assert_eq!(test.saved().city, "Tokyo");
    // Its own cache fills the board, tray icon and popup at once.
    assert_eq!(test.temperature(), Some(36.0));
    let look = tray_look(&test.app.settings, test.app.snapshot.as_ref(), false, false);
    assert!(look.tooltip.starts_with("Tokyo"), "{}", look.tooltip);
    assert_eq!(look.text, "36°");

    // Removing the shown city goes to the first one, and takes its cache along.
    assert!(test.cache_exists(&tokyo));
    test.ask(SettingsAction::RemoveCity(tokyo.clone()));
    assert_eq!(test.cities(), ["Hà Nội", "Osaka"]);
    assert_eq!(test.saved().city, "Hà Nội");
    assert_eq!(test.temperature(), Some(21.0));
    assert!(!test.cache_exists(&tokyo));
    test.ask(SettingsAction::RemoveCity(osaka));
    let hanoi = test.app.settings.cities[0].clone();
    test.ask(SettingsAction::RemoveCity(hanoi));
    assert_eq!(test.cities(), ["Hà Nội"]);
}

#[test]
fn a_found_location_is_added_even_when_the_panel_was_closed() {
    let mut test = TestApp::new("board-location", "circle");
    let ctx = test.ctx.clone();
    test.app.toggle_board_panel(&ctx, Tool::Cities);
    test.frame();
    test.app.board_editors.cities.busy = Some(SettingsBusy::Locating);
    test.app.toggle_board_panel(&ctx, Tool::Cities);
    test.frame();
    let located = |test: &mut TestApp, result| {
        let place = EditorPlace::Cities;
        let event = SettingsEvent::LocationFinished { place, result };
        test.app.settings_event_tx.send(event).unwrap();
        test.frame();
    };
    located(
        &mut test,
        Ok(weather::DetectedLocation {
            city: "Đà Nẵng".into(),
            country: "Việt Nam".into(),
            latitude: 16.07,
            longitude: 108.21,
            status: String::new(),
        }),
    );
    assert_eq!(test.cities(), ["Hà Nội", "Tokyo", "Đà Nẵng"]);
    assert_eq!(test.app.board_editors.cities.busy, None);
    located(&mut test, Err("Vị trí đang tắt".into()));
    let editor = &test.app.board_editors.cities;
    assert!(editor.status_is_error && editor.status == "Vị trí đang tắt");
    assert_eq!(test.cities().len(), 3);
}

/// When the file cannot be written, the board must not show a change that is
/// gone after a restart.
#[test]
fn a_city_change_that_cannot_be_saved_is_reported() {
    let mut test = TestApp::new("board-readonly", "circle");
    let before = test.app.settings.clone();
    // A folder in the place of the file.
    let blocked = test.folder.0.join("blocked");
    fs::create_dir_all(blocked.join("inside")).unwrap();
    test.app.settings_path = blocked;
    let tokyo = before.cities[1].clone();
    test.app.settings_modified = fs::metadata(&test.app.settings_path)
        .and_then(|meta| meta.modified())
        .ok();
    test.ask(SettingsAction::RemoveCity(tokyo.clone()));
    test.ask(SettingsAction::AddCity(SavedCity::from_search(&osaka())));
    assert_eq!(test.app.settings, before);
    assert!(test.cache_exists(&tokyo));
    let editor = &test.app.board_editors.cities;
    assert!(editor.status_is_error, "{}", editor.status);
    assert!(editor.status.contains("Không lưu được"));
}

#[test]
fn without_a_city_the_board_leads_to_the_cities_panel() {
    let mut test = TestApp::new("board-no-city", "circle");
    let ctx = test.ctx.clone();
    test.app.settings = Settings::default();
    save_settings_file(&test.app.settings_path, &test.app.settings).unwrap();
    test.app.snapshot = None;
    assert!(tray_status(&test.app.settings, false).contains("bảng Thành phố"));
    test.app.toggle_city_menu(&ctx);
    assert_eq!(test.app.tools.panel, Some(Tool::Cities));
    // The first city is shown at once.
    test.ask(SettingsAction::AddCity(SavedCity::from_search(&osaka())));
    assert_eq!(test.cities(), ["Osaka"]);
    assert_eq!(test.app.settings.city, "Osaka");
    assert!(test.app.refresh_in_flight);
}

#[test]
fn forecast_panels_scroll_to_the_last_column() {
    let mut board = Board::new(1.25);
    let weather = panel_snapshot(false);
    let hour = weather.hourly.last().unwrap().time.format("%H:%M");
    let day = day_label(weather.daily.last().unwrap().date, "vi");
    for (tool, last) in [(Tool::Hourly, hour.to_string()), (Tool::TenDays, day)] {
        board.view.state.panel = Some(tool);
        let shows = |output: &egui::FullOutput| {
            panel_texts(output)
                .iter()
                .any(|(text, rect, clip)| *text == last && clip.expand(0.6).contains_rect(*rect))
        };
        let center = panel_place(window(board.size), tool).center();
        assert!(!shows(&board.settle()), "{tool:?}");
        let [moved, press, _] = click_events(center);
        board.pass(vec![moved]);
        board.pass(vec![press]);
        for step in 1..=30 {
            let to = center - vec2(step as f32 * 40.0, 0.0);
            assert!(!board.pass(vec![egui::Event::PointerMoved(to)]).0.drag);
        }
        // Where the drag ended: at its start it would drag all the way back.
        let [_, _, release] = click_events(center - vec2(1200.0, 0.0));
        board.pass(vec![release]);
        let output = board.settle();
        assert!(
            shows(&output),
            "{tool:?}: no {last} in {:?}",
            panel_texts(&output)
        );
    }
}

/// The classic board has the same sizes.
#[test]
fn classic_text_fits_in_every_size() {
    std::thread::scope(|threads| {
        for (scale, language) in [(1.0, "vi"), (1.25, "vi"), (1.25, "en"), (1.5, "en")] {
            threads.spawn(move || {
                let mut board = Board::new(scale);
                board.classic = true;
                board.settings.language = language.into();
                for size in SIZES {
                    board.size = size;
                    let texts = panel_texts(&board.settle());
                    assert!(texts.len() > 40);
                    check_places(&texts, &format!("classic {language} {scale} {size:?}"));
                }
            });
        }
    });
}

/// Nothing is shortened, cut or written over something else.
fn check_places(texts: &[(String, Rect, Rect)], board: &str) {
    for (index, (text, rect, clip)) in texts.iter().enumerate() {
        let place = format!("{board} '{text}'");
        assert!(!text.contains('…'), "{place} shortened");
        assert!(clip.expand(0.6).contains_rect(*rect), "{place} cut");
        for (other, other_rect, _) in &texts[index + 1..] {
            let overlap = rect.intersect(*other_rect);
            assert!(
                !(overlap.width() > 1.0 && overlap.height() > 1.0),
                "{place} over '{other}'"
            );
        }
    }
}

const LONG_FOOTERS: [(&str, &str); 2] = [
    (
        "vi",
        "Cập nhật 2026-12-27 20:20 (59 phút trước) • Asia/Ho_Chi_Minh • Nguồn: Open-Meteo",
    ),
    (
        "en",
        "Updated 2026-12-27 20:20 (59 min ago) • Asia/Ho_Chi_Minh • Source: Open-Meteo",
    ),
];

#[test]
fn problem_and_update_offer_fit_in_the_footer() {
    let version = update::Version::parse("10.20.30").unwrap();
    for (language, footer) in LONG_FOOTERS {
        for update in [None, Some((version, false)), Some((version, true))] {
            let mut board = Board::new(1.25);
            board.settings.language = language.into();
            board.footer = footer.into();
            board.view.notice = true;
            board.update = update;
            let texts: Vec<_> = panel_texts(&board.settle())
                .into_iter()
                .filter(|(_, rect, _)| rect.top() > 446.0)
                .collect();
            assert_eq!(
                texts.iter().any(|(text, ..)| text == footer),
                update.is_none()
            );
            for (index, (text, rect, _)) in texts.iter().enumerate() {
                assert!(!text.contains('…'), "'{text}' shortened");
                assert!(window(board.size)
                    .shrink(8.0)
                    .x_range()
                    .contains(rect.right()));
                for (other, other_rect, _) in &texts[index + 1..] {
                    assert!(!rect.intersects(*other_rect), "'{text}' over '{other}'");
                }
            }
        }
    }
}

/// Without a problem the bottom of the scene is free, and the refresh button
/// tells how old the data is and where it comes from.
#[test]
fn age_and_source_are_in_the_refresh_tooltip_only() {
    for (language, footer) in LONG_FOOTERS {
        for size in SIZES {
            let mut board = Board::new(1.25);
            board.settings.language = language.into();
            board.footer = footer.into();
            board.size = size;
            let place = format!("{language} {size:?}");
            let output = board.settle();
            let texts = panel_texts(&output);
            assert!(!texts.iter().any(|(text, ..)| text.contains("Open-Meteo")));
            let layout = panel_layout(window(size));
            let low = |area: Rect| layout.footer.contains(area.center());
            let below: Vec<_> = texts.iter().filter(|(_, area, _)| low(*area)).collect();
            assert!(below.is_empty(), "{place}: {below:?}");
            // No empty pill either: the middle of it belongs to the window.
            assert!(board.click(layout.footer.center()).0.drag, "{place}");

            let button = layout.header.left_center() + vec2(ROUND_BUTTON_SIZE / 2.0, 0.0);
            board.time.set(Some(10.0));
            board.pass(vec![egui::Event::PointerMoved(button)]);
            let mut shown = Vec::new();
            for step in 1..6 {
                board.time.set(Some(10.0 + step as f64));
                shown = panel_texts(&board.pass(Vec::new()).2);
            }
            let (text, area, clip) = shown
                .iter()
                .find(|(text, ..)| text.contains(footer))
                .unwrap_or_else(|| panic!("{place}: no tooltip in {shown:?}"));
            let refresh = tr(language, "Làm mới ngay", "Refresh now");
            assert!(text.starts_with(refresh), "{place}: {text}");
            assert!(window(size).contains_rect(*area), "{place}: {area:?}");
            assert!(clip.expand(0.6).contains_rect(*area), "{place}");
        }
    }
}

#[test]
fn only_problems_are_written_on_the_scene() {
    let mut test = TestApp::new("board-notice", "circle");
    let app = &mut test.app;
    assert!(app.footer_text().contains("Open-Meteo"));
    assert!(!app.footer_is_notice());
    // A running refresh is no problem.
    app.refresh_in_flight = true;
    assert!(!app.footer_is_notice());
    app.refresh_in_flight = false;
    app.last_error = Some("offline".into());
    app.status_message = "Mất mạng".into();
    assert!(app.footer_is_notice());
    assert_eq!(app.footer_text(), "Mất mạng");
    app.last_error = None;
    app.settings_warning = Some("settings.toml".into());
    assert!(app.footer_is_notice());
    assert_eq!(app.footer_text(), "settings.toml");
}

#[test]
fn the_calendar_is_called_daily() {
    assert_eq!(Tool::TenDays.label("en"), "Daily");
    assert_eq!(Tool::TenDays.label("vi"), "Theo ngày");
    let mut board = Board::new(1.25);
    for (language, heading, title) in [
        ("vi", "DỰ BÁO THEO NGÀY", "Dự báo theo ngày"),
        ("en", "DAILY FORECAST", "Daily forecast"),
    ] {
        board.settings.language = language.into();
        for (classic, panel, wanted) in [
            (true, None, heading),
            (false, None, Tool::TenDays.label(language)),
            (false, Some(Tool::TenDays), title),
        ] {
            board.classic = classic;
            board.view.state.panel = panel;
            let texts = panel_texts(&board.settle());
            assert!(texts.iter().any(|(text, ..)| text == wanted), "{wanted}");
        }
    }
}

#[test]
fn only_a_visible_scene_asks_for_frames() {
    let mut board = Board::new(1.0);
    let delay = |board: &Board| {
        board.settle();
        // Past the short follow-up frames egui itself wants.
        for _ in 0..20 {
            board.pass(Vec::new());
        }
        board.pass(Vec::new()).2.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    assert!(delay(&board) > Duration::from_secs(60));
    board.view.animate = true;
    assert!(delay(&board) <= FRAME_PAUSE);
}

/// Version 0.1.3 had one board and saved no style. Its file loads as it is and
/// opens the circle; a chosen style survives saving and loading.
#[test]
fn settings_of_version_0_1_3_load_and_open_the_circle() {
    let folder = TestFolder(test_folder("settings-0-1-3"));
    let path = folder.0.join("settings.toml");
    let old = r#"city = "Tokyo"
country = "Nhật Bản"
latitude = 35.6895
longitude = 139.6917
timezone = "Asia/Tokyo"
temperature_unit = "fahrenheit"
refresh_minutes = 45
language = "en"
theme = "light"

[[cities]]
city = "Hà Nội"
country = "Việt Nam"
latitude = 21.0245
longitude = 105.8412
timezone = "auto"

[[cities]]
city = "Tokyo"
country = "Nhật Bản"
latitude = 35.6895
longitude = 139.6917
timezone = "Asia/Tokyo"
"#;
    fs::write(&path, old).unwrap();
    let load = Settings::load(&path);
    assert_eq!(load.warning, None);
    let mut settings = load.settings;
    assert_eq!(settings.board_style, "circle");
    assert_eq!(settings.city, "Tokyo");
    assert_eq!(settings.cities.len(), 2);
    assert_eq!(settings.temperature_unit, "fahrenheit");
    assert_eq!(settings.refresh_minutes, 45);
    assert_eq!(settings.language, "en");
    assert_eq!(settings.theme, "light");
    for style in ["classic", "circle"] {
        settings.board_style = style.into();
        save_settings_file(&path, &settings).unwrap();
        let load = Settings::load(&path);
        assert_eq!(load.warning, None);
        assert_eq!(load.settings, settings);
    }
    // A new installation.
    fs::remove_file(&path).unwrap();
    assert_eq!(Settings::load(&path).settings.board_style, "circle");
    assert_eq!(Settings::load(&path).settings.board_style, "circle");

    // And that version is offered this one.
    let version = |text| update::Version::parse(text).unwrap();
    assert!(version("0.1.3") < version(update::CURRENT_VERSION));
}

#[test]
fn board_style_defaults_to_the_circle_and_can_be_switched() {
    let old: Settings = toml::from_str("city = \"Hanoi\"\ntheme = \"light\"\n").unwrap();
    assert_eq!(old.board_style, "circle");
    assert_eq!((old.city.as_str(), old.theme.as_str()), ("Hanoi", "light"));
    let mut settings = Settings {
        board_style: " Classic ".into(),
        ..Settings::default()
    };
    assert!(settings.normalize().is_empty());
    assert_eq!(settings.board_style, "classic");
    settings.board_style = "castle".into();
    assert_eq!(settings.normalize().len(), 1);
    assert_eq!(settings.board_style, "circle");

    let ctx = lato_context(1.25);
    let mut editor = SettingsEditor {
        open: true,
        ..SettingsEditor::default()
    };
    settings_pass(&ctx, &mut editor, Vec::new());
    let output = settings_pass(&ctx, &mut editor, Vec::new());
    for old in ["Cắm trại", "Campsite", "Anime"] {
        let texts = panel_texts(&output);
        assert!(!texts.iter().any(|(text, ..)| text.contains(old)), "{old}");
    }
    for (label, style) in [("Cổ điển", "classic"), ("Vòng tròn", "circle")] {
        let (_, rect, _) = panel_texts(&output)
            .into_iter()
            .find(|(text, ..)| text == label)
            .expect("a board style button");
        for event in click_events(rect.center()) {
            settings_pass(&ctx, &mut editor, vec![event]);
        }
        assert_eq!(editor.draft.board_style, style);
    }
}

/// The circle and the classic board stay as they were chosen. The campsite and
/// the anime asked of older versions are gone: their files load, get the circle
/// and a warning that says so.
#[test]
fn old_and_unknown_board_styles_become_the_circle() {
    let folder = TestFolder(test_folder("board-styles"));
    let path = folder.0.join("settings.toml");
    for (line, style, warning) in [
        ("board_style = \"classic\"", "classic", None),
        ("board_style = \"circle\"", "circle", None),
        ("board_style = \" CIRCLE \"", "circle", None),
        ("", "circle", None),
        (
            "board_style = \"campsite\"",
            "circle",
            Some("'campsite' is no longer supported"),
        ),
        (
            "board_style = \" Anime \"",
            "circle",
            Some("'Anime' is no longer supported"),
        ),
        ("board_style = \"\"", "circle", Some("'' is invalid")),
        (
            "board_style = \"spaceship\"",
            "circle",
            Some("'spaceship' is invalid"),
        ),
    ] {
        fs::write(&path, format!("city = \"Tokyo\"\n{line}\n")).unwrap();
        let load = Settings::load(&path);
        assert_eq!(load.settings.city, "Tokyo", "{line}");
        assert_eq!(load.settings.board_style, style, "{line}");
        assert_eq!(load.warning.is_some(), warning.is_some(), "{line}");
        if let (Some(told), Some(wanted)) = (load.warning, warning) {
            assert!(told.contains(wanted), "{told}");
            assert!(told.contains("circle is being used"), "{told}");
        }
        // Saved by this version it is a style of this version.
        save_settings_file(&path, &load.settings).unwrap();
        let again = Settings::load(&path);
        assert_eq!((again.settings, again.warning), (load.settings, None));
    }
    assert_eq!(Settings::default().board_style, "circle");
    let codes = BoardStyle::ALL.map(|style| (style.code(), style.label("vi"), style.label("en")));
    assert_eq!(
        codes,
        [
            ("circle", "Vòng tròn", "Circle"),
            ("classic", "Cổ điển", "Classic")
        ]
    );
    for old in BoardStyle::REMOVED {
        assert_eq!(BoardStyle::parse(old), None);
    }
}

/// The old value opens a working board, and says why it is another one.
#[test]
fn a_file_of_the_campsite_opens_the_circle() {
    for old in ["campsite", "anime"] {
        let test = TestApp::new(&format!("board-from-{old}"), old);
        assert!(test.app.circle_board());
        assert!(test.app.footer_is_notice());
        let told = test.app.footer_text();
        assert!(told.contains(old) && told.contains("no longer supported"));
    }
}

// ---------------------------------------------------------------------------
// Pictures of the board, to look at while drawing it
// ---------------------------------------------------------------------------

struct Picture {
    name: &'static str,
    feels: f64,
    code: u8,
    /// Of the day in the city, with sunrise at 6 and sunset at 18.
    hour: f64,
    tool: Option<Tool>,
    size: Vec2,
    /// Seconds after its panel was opened, for a picture on the way.
    after: Option<f64>,
}

fn picture(name: &'static str, feels: f64, code: u8, hour: f64) -> Picture {
    Picture {
        name,
        feels,
        code,
        hour,
        tool: None,
        size: BOARD,
        after: None,
    }
}

impl Picture {
    fn with(self, tool: Tool) -> Self {
        Self {
            tool: Some(tool),
            ..self
        }
    }

    fn sized(self, size: Vec2) -> Self {
        Self { size, ..self }
    }
}

fn preview_folder() -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/board-preview");
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// The classic board, in the usual and in other sizes, and the panels that
/// depend on what was typed in them, as PNG files in target/board-preview:
/// cargo test preview_ -- --ignored
#[test]
#[ignore = "writes pictures to target/board-preview"]
fn preview_classic_and_editors() {
    let [small, _, _, large, tall, _, _, full] = SIZES;
    // The theme is shared by all threads, so one theme after the other.
    for (light, theme) in [(false, "dark"), (true, "light")] {
        set_ui_appearance(light, Some(Color32::from_rgb(0, 120, 215)), None);
        let pictures = [
            picture("classic-usual", 16.0, 1, 10.0),
            picture("classic-settings", 16.0, 1, 10.0).with(Tool::Settings),
            picture("classic-results", 16.0, 1, 10.0).with(Tool::Settings),
            picture("settings", 24.0, 1, 10.0).with(Tool::Settings),
            picture("settings-classic", 5.0, 1, 21.0).with(Tool::Settings),
            picture("cities-results", 16.0, 1, 10.0).with(Tool::Cities),
            picture("cities-many", 5.0, 1, 21.0).with(Tool::Cities),
        ];
        draw_pictures(&preview_folder(), theme, 1.25, &pictures);
    }
    set_ui_appearance(false, Some(Color32::from_rgb(0, 120, 215)), None);
    let pictures = [
        picture("classic-small", 16.0, 1, 10.0).sized(small),
        picture("classic-large", 16.0, 1, 10.0).sized(large),
        picture("classic-full", 16.0, 1, 10.0).sized(full),
        picture("classic-settings-small", 16.0, 1, 10.0).sized(small),
        picture("classic-settings-tall", 16.0, 1, 10.0).sized(tall),
        picture("classic-settings-many", 16.0, 1, 10.0).sized(large),
        picture("classic-settings-full", 16.0, 1, 10.0).sized(full),
    ]
    .map(|picture| match picture.name.contains("settings") {
        true => picture.with(Tool::Settings),
        false => picture,
    });
    draw_pictures(&preview_folder(), "size", 1.25, &pictures);
    let picture = picture("classic-settings", 16.0, 1, 10.0).with(Tool::Settings);
    draw_pictures(&preview_folder(), "size-200", 2.0, &[picture.sized(small)]);
}

/// The circle board, closed and open, in every kind of weather and light.
/// PREVIEW_ONLY, PREVIEW_ZOOM, PREVIEW_LIGHT and PREVIEW_LANGUAGE choose.
#[test]
#[ignore = "writes pictures to target/board-preview"]
fn preview_circle() {
    let only = env::var("PREVIEW_ONLY").unwrap_or_default();
    let on_the_way = |name, after| Picture {
        after: Some(after),
        ..picture(name, 17.0, 1, 17.75).with(Tool::Hourly)
    };
    let [small, _, _, large, tall, wide, _, full] = SIZES;
    let pictures: Vec<_> = [
        picture("circle-dusk", 17.0, 1, 17.75),
        picture("circle-hourly", 17.0, 1, 17.75).with(Tool::Hourly),
        picture("circle-rain", 20.0, 65, 14.0),
        picture("circle-night", 18.0, 0, 22.5),
        picture("circle-day", 23.0, 1, 9.5),
        picture("circle-dawn", 16.0, 1, 6.2),
        picture("circle-cloudy", 18.0, 3, 15.0),
        picture("circle-storm-night", 24.0, 95, 21.0),
        picture("circle-drizzle", 18.0, 51, 9.0),
        picture("circle-fog", 14.0, 45, 8.0),
        picture("circle-snow", -2.0, 73, 11.0),
        picture("circle-snow-night", -4.0, 73, 20.0),
        picture("circle-cold", 6.0, 0, 10.0),
        // Tokyo at 4 °C on a clear night, and both sides of the 15 °C.
        picture("circle-tokyo-night", 3.0, 0, 20.5),
        // The one above stands still, with paler flakes. This is what is seen
        // while they fall.
        Picture {
            after: Some(4.0),
            ..picture("circle-tokyo-moving", 3.0, 0, 20.5)
        },
        picture("circle-15-0-night", 14.0, 0, 21.0),
        picture("circle-15-1-night", 14.1, 0, 21.0),
        picture("circle-cold-dawn", 3.0, 1, 6.2),
        picture("circle-cold-dusk", 3.0, 1, 17.75),
        picture("circle-cold-rain", 5.0, 65, 14.0),
        picture("circle-cold-storm", 8.0, 95, 21.0),
        picture("circle-cold-fog", 4.0, 45, 8.0),
        picture("circle-cold-hourly", 3.0, 0, 20.5).with(Tool::Hourly),
        picture("circle-cold-settings", 6.0, 0, 10.0).with(Tool::Settings),
        picture("circle-cold-small", 3.0, 0, 20.5).sized(small),
        picture("circle-cold-full", 3.0, 0, 20.5).sized(full),
        picture("circle-hot", 36.0, 0, 13.0),
        picture("circle-daily", 23.0, 1, 9.5).with(Tool::TenDays),
        picture("circle-cities", 17.0, 1, 17.75).with(Tool::Cities),
        picture("circle-wind", 18.0, 0, 22.5).with(Tool::WindUv),
        picture("circle-settings", 23.0, 1, 9.5).with(Tool::Settings),
        picture("circle-rain-hourly", 20.0, 65, 14.0).with(Tool::Hourly),
        on_the_way("circle-way-1", 0.03),
        on_the_way("circle-way-2", 0.09),
        picture("circle-small", 17.0, 1, 17.75).sized(small),
        picture("circle-small-settings", 17.0, 1, 17.75)
            .with(Tool::Settings)
            .sized(small),
        picture("circle-large", 23.0, 1, 16.0).sized(large),
        picture("circle-tall", 17.0, 1, 17.75).sized(tall),
        picture("circle-tall-daily", 17.0, 1, 17.75)
            .with(Tool::TenDays)
            .sized(tall),
        picture("circle-wide", 18.0, 0, 22.5).sized(wide),
        picture("circle-full", 17.0, 1, 17.75).sized(full),
        picture("circle-full-hourly", 17.0, 1, 17.75)
            .with(Tool::Hourly)
            .sized(full),
        picture("circle-full-settings", 23.0, 1, 9.5)
            .with(Tool::Settings)
            .sized(full),
    ]
    .into_iter()
    .filter(|picture| only.split(',').any(|part| picture.name.contains(part)))
    .collect();
    let zoom = env::var("PREVIEW_ZOOM")
        .ok()
        .and_then(|zoom| zoom.parse().ok());
    let zoom = zoom.unwrap_or(1.25_f32);
    let light = env::var("PREVIEW_LIGHT").is_ok();
    set_ui_appearance(light, Some(Color32::from_rgb(0, 120, 215)), None);
    let theme = format!("{}{:.0}", if light { "light-" } else { "" }, zoom * 100.0);
    draw_pictures(&preview_folder(), &theme, zoom, &pictures);
}

fn draw_pictures(folder: &Path, theme: &str, zoom: f32, pictures: &[Picture]) {
    std::thread::scope(|threads| {
        for picture in pictures {
            threads.spawn(move || {
                let name = picture.name;
                let mut board = Board::new(zoom);
                let mut weather = panel_snapshot(false);
                weather.current_temperature = picture.feels + 1.0;
                weather.apparent_temperature = Some(picture.feels);
                weather.weather_code = Some(picture.code);
                weather.humidity = Some(78);
                weather.wind_speed = Some(12.0);
                set_clock(&mut weather, picture.hour);
                board.snapshot = Some(weather);
                board.size = picture.size;
                if !name.starts_with("classic") {
                    board.location = "Hà Nội".into();
                    board.settings.language = env::var("PREVIEW_LANGUAGE").unwrap_or("vi".into());
                }
                let mut fonts = Vec::new();
                if let Some(after) = picture.after {
                    board.view.animate = true;
                    for time in [1.0, 1.1, 1.2] {
                        board.time.set(Some(time));
                        fonts.push(board.pass(Vec::new()).2.textures_delta);
                    }
                    board.view.state.panel = picture.tool;
                    fonts.push(board.pass(Vec::new()).2.textures_delta);
                    board.time.set(Some(1.2 + after));
                }
                board.view.state.panel = picture.tool;
                board.maximized = picture.size == SIZES[7];
                board.classic = name.starts_with("classic");
                if board.classic {
                    board.settings.board_style = "classic".into();
                    board.settings.theme = if theme == "light" { theme } else { "dark" }.into();
                }
                fonts.push(board.pass(Vec::new()).2.textures_delta);
                prepare_panel(&mut board, name);
                let mut canvas = Canvas::new(board.size, zoom);
                let mut output = None;
                // Some of them scroll to what was found.
                for _ in 0..25 {
                    let pass = board.pass(Vec::new()).2;
                    fonts.push(pass.textures_delta.clone());
                    fonts.drain(..).for_each(|delta| canvas.load_fonts(&delta));
                    output = Some(pass);
                }
                let output = output.unwrap();
                for part in board.ctx.tessellate(output.shapes, zoom) {
                    if let egui::epaint::Primitive::Mesh(mesh) = &part.primitive {
                        canvas.draw(mesh, &[part.clip_rect]);
                    }
                }
                canvas.save(&folder.join(format!("{name}-{theme}.png")));
            });
        }
    });
}

/// What the pictures of the Settings and Cities panels show.
fn prepare_panel(board: &mut Board, name: &str) {
    let editors = &mut *board.editors.borrow_mut();
    match name {
        "settings-classic" => {
            editors.settings.draft.board_style = "classic".into();
            editors.settings.draft.start_with_windows = true;
        }
        "classic-settings-many" => {
            for index in 0..12 {
                let city = place(&format!("Thành phố số {index}"), "Việt Nam", None);
                editors.settings.draft.list.cities.push(city);
            }
        }
        "classic-results" => {
            editors.settings.search_query = "Osaka".into();
            let generation = editors.settings.search_generation;
            let found = Ok(vec![osaka(); 4]);
            editors.settings.search_finished(generation, found);
        }
        "cities-results" => {
            editors.cities.search_query = "Springfield".into();
            let regions = ["Missouri", "Massachusetts", "Illinois", "Oregon", "Ohio"];
            let results = regions.map(|region| weather::CityResult {
                name: "Springfield".into(),
                region: Some(region.into()),
                country: Some("Hoa Kỳ".into()),
                ..osaka()
            });
            let generation = editors.cities.search_generation;
            editors
                .cities
                .search_finished(generation, Ok(results.into()));
        }
        "cities-many" => {
            for index in 0..12 {
                let name = format!("Thành phố số {index}");
                let city = place(&name, "Việt Nam", Some((index as f64, 0.0)));
                board.settings.cities.push(city);
            }
            let labels = city_labels(&board.settings.cities, "vi");
            let next = "Bấm tên để xem.";
            editors.cities.report_added(labels, Ok(5), None, next);
        }
        _ => {}
    }
}

/// A small software renderer for egui meshes.
struct Canvas {
    size: [usize; 2],
    scale: f32,
    pixels: Vec<[f32; 4]>,
    font: egui::ColorImage,
}

impl Canvas {
    fn new(size: Vec2, scale: f32) -> Self {
        let size = [(size.x * scale) as usize, (size.y * scale) as usize];
        Self {
            size,
            scale,
            pixels: vec![[0.16, 0.18, 0.22, 1.0]; size[0] * size[1]],
            font: egui::ColorImage::default(),
        }
    }

    fn load_fonts(&mut self, delta: &egui::TexturesDelta) {
        for (_, change) in &delta.set {
            let egui::ImageData::Color(image) = &change.image;
            match change.pos {
                None => self.font = image.as_ref().clone(),
                Some([left, top]) => {
                    for y in 0..image.size[1] {
                        for x in 0..image.size[0] {
                            self.font[(left + x, top + y)] = image[(x, y)];
                        }
                    }
                }
            }
        }
    }

    fn texel(&self, uv: Pos2) -> [f32; 4] {
        let [width, height] = self.font.size;
        let (x, y) = (uv.x * width as f32 - 0.5, uv.y * height as f32 - 0.5);
        let mut sum = [0.0; 4];
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let share = (1.0 - (x - x.floor() - dx).abs()) * (1.0 - (y - y.floor() - dy).abs());
            let at = (
                ((x.floor() + dx).max(0.0) as usize).min(width - 1),
                ((y.floor() + dy).max(0.0) as usize).min(height - 1),
            );
            for (sum, part) in sum.iter_mut().zip(self.font[at].to_array()) {
                *sum += share * part as f32 / 255.0;
            }
        }
        sum
    }

    /// Regions must not overlap.
    fn draw(&mut self, mesh: &egui::Mesh, regions: &[Rect]) {
        let regions: Vec<_> = regions.iter().map(|region| *region * self.scale).collect();
        for corners in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|index| mesh.vertices[corners[index] as usize]);
            let [pa, pb, pc] = [a, b, c].map(|vertex| vertex.pos * self.scale);
            let area = (pb - pa).rot90().dot(pc - pa);
            if area.abs() < 1e-6 {
                continue;
            }
            let whole = Rect::from_points(&[pa, pb, pc]);
            for clip in regions.iter().filter(|clip| clip.intersects(whole)) {
                let bounds = whole.intersect(*clip);
                let columns = bounds.left().max(0.0) as usize
                    ..(bounds.right().max(0.0).ceil() as usize).min(self.size[0]);
                for y in bounds.top().max(0.0) as usize
                    ..(bounds.bottom().max(0.0).ceil() as usize).min(self.size[1])
                {
                    for x in columns.clone() {
                        let middle = pos2(x as f32 + 0.5, y as f32 + 0.5);
                        if !clip.contains(middle) {
                            continue;
                        }
                        // A hair off the middle, so an edge shared by two triangles
                        // is painted once, as a graphics card does.
                        let point = middle + vec2(0.0013, 0.0007);
                        let wb = (point - pa).rot90().dot(pc - pa) / area;
                        let wc = (pb - pa).rot90().dot(point - pa) / area;
                        let wa = 1.0 - wb - wc;
                        if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                            continue;
                        }
                        let texel = self.texel(
                            (a.uv.to_vec2() * wa + b.uv.to_vec2() * wb + c.uv.to_vec2() * wc)
                                .to_pos2(),
                        );
                        let [ca, cb, cc] = [a, b, c].map(|vertex| vertex.color.to_array());
                        let source: [f32; 4] = std::array::from_fn(|part| {
                            texel[part]
                                * (ca[part] as f32 * wa
                                    + cb[part] as f32 * wb
                                    + cc[part] as f32 * wc)
                                / 255.0
                        });
                        let pixel = &mut self.pixels[y * self.size[0] + x];
                        for (old, new) in pixel.iter_mut().zip(source) {
                            *old = new + *old * (1.0 - source[3]);
                        }
                    }
                }
            }
        }
    }

    fn save(&self, path: &Path) {
        let mut rows = Vec::new();
        for row in self.pixels.chunks(self.size[0]) {
            rows.push(0);
            for pixel in row {
                rows.extend(
                    pixel[..3]
                        .iter()
                        .map(|part| (part * 255.0).min(255.0) as u8),
                );
            }
        }
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        packed.write_all(&rows).unwrap();
        let mut header = Vec::new();
        for length in self.size {
            header.extend((length as u32).to_be_bytes());
        }
        header.extend([8, 2, 0, 0, 0]);
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in [
            (b"IHDR", header),
            (b"IDAT", packed.finish().unwrap()),
            (b"IEND", Vec::new()),
        ] {
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(&data);
            file.extend((data.len() as u32).to_be_bytes());
            file.extend(kind);
            file.extend(&data);
            file.extend(crc.sum().to_be_bytes());
        }
        fs::write(path, file).unwrap();
    }
}
