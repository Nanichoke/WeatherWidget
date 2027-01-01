//! The circle board: where its sectors are and what they do, and that the ring
//! is gone while a panel is open.

use super::*;
use crate::board::circle::{flake_slant, large_icon, pill_places, sky_places, snow_for};

/// At the given degrees clockwise from the top, in radii from the middle.
fn on_ring(wheel: &Wheel, degrees: f32, away: f32) -> Pos2 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    wheel.center + vec2(sin, -cos) * wheel.radius * away
}

pub(super) fn circle_board(scale: f32, size: Vec2) -> Board {
    let mut board = Board::new(scale);
    board.size = size;
    board
}

fn wheel_of(board: &Board) -> Wheel {
    Wheel::new(window(board.size))
}

#[test]
fn sectors_are_equal_and_go_clockwise_from_the_top() {
    // What is painted there: Hourly, Daily, Cities, Wind & UV, Settings.
    let order = [
        Tool::Hourly,
        Tool::TenDays,
        Tool::Cities,
        Tool::WindUv,
        Tool::Settings,
    ];
    assert_eq!(Tool::ALL, order);
    for size in SIZES {
        let wheel = Wheel::new(window(size));
        let mut hits = [0; 5];
        for step in 0..720 {
            // Not exactly on a line between two sectors.
            let degrees = step as f32 * 0.5 + 0.25;
            let index = ((degrees + 36.0) / 72.0) as usize % 5;
            for away in [0.39, 0.6, 0.8, 0.999] {
                let tool = wheel.sector_at(on_ring(&wheel, degrees, away));
                assert_eq!(tool, Some(order[index]), "{size:?} {degrees} {away}");
                hits[index] += 1;
            }
            for away in [0.0, 0.2, 0.38, 1.002, 1.4] {
                let tool = wheel.sector_at(on_ring(&wheel, degrees, away));
                assert_eq!(tool, None, "{size:?} {degrees} {away}");
            }
        }
        assert_eq!(hits, [576; 5]);
    }
}

#[test]
fn ring_is_in_the_middle_and_nothing_lies_over_it() {
    for size in SIZES {
        let area = window(size);
        let layout = panel_layout(area);
        let wheel = Wheel::new(area);
        assert!((wheel.center.x - area.center().x).abs() < 0.6, "{size:?}");
        assert!((wheel.center.y - area.center().y).abs() < 14.0, "{size:?}");
        let ring = Rect::from_center_size(wheel.center, Vec2::splat(wheel.radius * 2.0));
        assert!(ring.top() >= layout.header.bottom() && ring.bottom() <= area.bottom() - 6.0);
        // It is the largest thing of the board.
        assert!(wheel.radius >= 0.3 * area.height().min(area.width() * 0.6));

        let pills = pill_places(area, &wheel);
        for (index, pill) in pills.iter().enumerate() {
            assert!(area.shrink(8.0).contains_rect(*pill), "{size:?} {pill:?}");
            let near = pill.clamp(wheel.center).distance(wheel.center);
            assert!(near > wheel.radius + 6.0, "{size:?} {pill:?} on the ring");
            // Two on the left, two on the right, as far from the ring.
            assert_eq!(pill.center().x < wheel.center.x, index < 2);
            let mirrored = pills[(index + 2) % 4];
            assert!((pill.center().y - mirrored.center().y).abs() < 0.1);
            let away = (pill.center().x + mirrored.center().x) / 2.0;
            assert!((away - wheel.center.x).abs() < 0.1);
        }
        assert!(!pills[0].intersects(pills[1]) && !pills[2].intersects(pills[3]));

        let (center, high) = large_icon(area);
        let icon = Rect::from_center_size(center, Vec2::splat(high));
        assert!(area.contains_rect(icon) && icon.top() > layout.header.bottom());
        // Larger than in the ring.
        assert!(high > wheel.radius * 0.7, "{size:?} {high}");
        for tool in Tool::ALL {
            let panel = panel_place(area, tool);
            assert!(area.shrink(6.0).contains_rect(panel), "{size:?} {tool:?}");
            assert!(panel.top() >= layout.header.bottom());
            assert!(icon.right() < panel.left(), "{size:?} {tool:?}");
        }
    }
}

#[test]
fn whole_sectors_answer_and_the_rest_moves_the_window() {
    // Every size at 125 %, the usual one also at other scales.
    let usual = [(1.0, BOARD), (1.5, BOARD)];
    std::thread::scope(|threads| {
        for (scale, size) in SIZES.map(|size| (1.25, size)).into_iter().chain(usual) {
            threads.spawn(move || check_wheel_clicks(scale, size));
        }
    });
}

fn check_wheel_clicks(scale: f32, size: Vec2) {
    // One board for all, which has had another size before.
    let mut board = circle_board(scale, vec2(900.0, 600.0));
    board.settle();
    board.size = size;
    for snapshot in [None, Some(panel_snapshot(false))] {
        board.snapshot = snapshot;
        let wheel = wheel_of(&board);
        for (index, tool) in Tool::ALL.into_iter().enumerate() {
            for (turn, away) in [(0.0, 0.7), (-34.0, 0.42), (34.0, 0.97), (0.0, 0.41)] {
                let point = on_ring(&wheel, index as f32 * 72.0 + turn, away);
                let (actions, asked) = board.click(point);
                let only = BoardActions {
                    tool: Some(tool),
                    ..BoardActions::default()
                };
                assert_eq!(asked, only, "{size:?} {tool:?} {turn} {away}");
                assert_eq!(actions, PanelActions::default());
            }
        }
        // The middle, and beside the ring.
        for (degrees, away) in [(0.0, 0.0), (90.0, 0.3), (200.0, 0.36), (135.0, 1.06)] {
            let (actions, asked) = board.click(on_ring(&wheel, degrees, away));
            assert_eq!(asked, BoardActions::default(), "{size:?} {degrees} {away}");
            assert!(actions.drag, "{size:?} {degrees} {away}");
        }
    }
}

#[test]
fn hovered_sector_shows_a_hand_and_a_hint() {
    let board = circle_board(1.25, BOARD);
    let wheel = wheel_of(&board);
    board.settle();
    let hover = |degrees: f32, away: f32| {
        let point = on_ring(&wheel, degrees, away);
        board.time.set(Some(board.time.get().unwrap_or(1.0) + 5.0));
        board.pass(vec![egui::Event::PointerMoved(point)]);
        // The hint waits until the pointer rests.
        for _ in 0..6 {
            board.time.set(board.time.get().map(|time| time + 0.4));
            board.pass(Vec::new());
        }
        let output = board.pass(Vec::new()).2;
        let texts = panel_texts(&output);
        let hint = texts.iter().any(|(text, ..)| text.contains(": "));
        (output.platform_output.cursor_icon, hint)
    };
    for index in 0..5 {
        let (cursor, hint) = hover(index as f32 * 72.0 + 20.0, 0.9);
        assert_eq!(cursor, egui::CursorIcon::PointingHand, "{index}");
        assert!(hint, "{index}");
    }
    let (cursor, hint) = hover(0.0, 0.1);
    assert!(cursor != egui::CursorIcon::PointingHand && !hint);
}

#[test]
fn sectors_can_be_reached_and_opened_by_keyboard() {
    let key = |key| {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    let board = circle_board(1.25, BOARD);
    board.settle();
    let mut opened = Vec::new();
    for _ in 0..14 {
        board.pass(key(egui::Key::Tab));
        board.pass(Vec::new());
        opened.extend(board.pass(key(egui::Key::Enter)).1.tool);
    }
    opened.dedup();
    assert_eq!(opened[..5], Tool::ALL, "{opened:?}");
}

/// The header gear asks for the same panel as the backpack; the close button
/// and nothing else in the panel closes it, and the ring does not answer below.
#[test]
fn open_panel_closes_and_hides_the_sectors() {
    let mut board = circle_board(1.25, BOARD);
    let gear = panel_layout(window(BOARD)).header.right_center() - vec2(110.0, 0.0);
    for size in [SIZES[0], BOARD, SIZES[4], SIZES[7]] {
        board.size = size;
        for tool in Tool::ALL {
            board.view.state.panel = Some(tool);
            let panel = panel_place(window(size), tool);
            let (actions, asked) = board.click(panel.right_top() + vec2(-27.0, 24.0));
            assert!(
                asked.close_panel && asked.tool.is_none(),
                "{size:?} {tool:?}"
            );
            assert!(!actions.close && !actions.drag);
            let (actions, asked) = board.click(panel.left_bottom() + vec2(3.0, -14.0));
            assert!(!actions.drag && asked == BoardActions::default());
            // Where a sector was before.
            let wheel = wheel_of(&board);
            let (_, asked) = board.click(on_ring(&wheel, 288.0, 0.9));
            assert_eq!(asked.tool, None, "{size:?} {tool:?}");
            assert!(!asked.close_panel);
        }
    }
    board.size = BOARD;
    board.view.state.panel = None;
    let opened = (0..40).any(|step| {
        board
            .click(gear + vec2(step as f32 * 2.0 - 40.0, 0.0))
            .0
            .open_settings
    });
    assert!(opened, "the gear in the header");
}

const PILLS: [&str; 4] = ["Độ ẩm ", "UV ", "Gió ", "Mưa "];

/// Closed: the ring with all it says. Open: only the chosen icon and its panel.
/// Closed again: the same as at first.
#[test]
fn ring_leaves_completely_and_comes_back() {
    let mut board = circle_board(1.25, BOARD);
    board.view.animate = true;
    let names = |board: &Board, time: f64| {
        let mut output = None;
        // The first pass of an animation still has its old value.
        for step in 0..3 {
            board.time.set(Some(time + step as f64 * 0.001));
            output = Some(board.pass(Vec::new()).2);
        }
        let texts = panel_texts(&output.unwrap()).into_iter();
        texts.map(|(text, ..)| text).collect::<Vec<_>>()
    };
    names(&board, 1.0);
    let closed = names(&board, 1.5);
    let mut time = 2.0;
    for tool in Tool::ALL {
        let count = |names: &[String], tool: Tool| {
            let label = tool.label("vi");
            names.iter().filter(|text| *text == label).count()
        };
        for tool in Tool::ALL {
            assert_eq!(count(&closed, tool), 1, "{tool:?} in the ring");
        }
        for pill in PILLS {
            assert!(closed.iter().any(|text| text.starts_with(pill)), "{pill}");
        }
        board.view.state.panel = Some(tool);
        names(&board, time);
        let way = names(&board, time + 0.03);
        assert!(way.len() > closed.len(), "both are there on the way");
        // 240 ms are the longest it may take.
        let open = names(&board, time + 0.245);
        assert!(count(&open, tool) >= 1);
        for other in Tool::ALL.into_iter().filter(|other| *other != tool) {
            assert_eq!(count(&open, other), 0, "{other:?} beside {tool:?}");
        }
        if tool != Tool::WindUv {
            for pill in PILLS {
                let there = open.iter().any(|text| text.starts_with(pill));
                assert!(!there, "{pill} beside {tool:?}");
            }
        }
        board.view.state.panel = None;
        names(&board, time + 1.0);
        assert_ne!(names(&board, time + 1.03), closed);
        assert_eq!(names(&board, time + 1.245), closed, "after {tool:?}");
        time += 2.0;
    }
}

#[test]
fn circle_needs_no_frames_when_it_stands_still() {
    for animate in [true, false] {
        let mut board = circle_board(1.25, BOARD);
        board.view.animate = animate;
        let delay = |board: &Board, time: f64| {
            board.time.set(Some(time));
            let output = board.pass(Vec::new()).2;
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for step in 0..30 {
            delay(&board, 1.0 + step as f64 * 0.1);
        }
        let mut time = 4.5;
        for panel in [Some(Tool::Hourly), Some(Tool::Settings), None] {
            board.view.state.panel = panel;
            delay(&board, time);
            if animate {
                assert_eq!(delay(&board, time + 0.05), Duration::ZERO, "{panel:?}");
            }
            for step in 0..30 {
                delay(&board, time + 0.5 + step as f64 * 0.01);
            }
            let calm = delay(&board, time + 0.9);
            if animate {
                assert!(calm > FRAME_PAUSE / 2 && calm <= FRAME_PAUSE, "{calm:?}");
            } else {
                assert!(calm > Duration::from_millis(400), "{panel:?} {calm:?}");
            }
            time += 1.0;
        }
        if !animate {
            for step in 0..20 {
                delay(&board, time + step as f64);
            }
            assert!(delay(&board, time + 30.0) > Duration::from_secs(60));
        }
    }
}

#[test]
fn circle_opens_at_once_with_less_motion() {
    let mut board = circle_board(1.25, BOARD);
    board.time.set(Some(1.0));
    board.settle();
    for (time, panel) in [
        (2.0, Some(Tool::Hourly)),
        (2.1, Some(Tool::Settings)),
        (2.2, None),
    ] {
        board.view.state.panel = panel;
        let texts = |time| {
            board.time.set(Some(time));
            let texts = panel_texts(&board.pass(Vec::new()).2).into_iter();
            texts
                .map(|(text, rect, _)| (text, rect.round_ui()))
                .collect::<Vec<_>>()
        };
        texts(time);
        assert_eq!(texts(time + 0.001), texts(time + 5.0), "{panel:?}");
    }
}

#[test]
fn circle_text_is_complete_and_does_not_overlap() {
    std::thread::scope(|threads| {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (language, fahrenheit) in [("vi", false), ("en", true)] {
                threads.spawn(move || check_circle_texts(scale, language, fahrenheit));
            }
        }
    });
}

fn check_circle_texts(scale: f32, language: &str, fahrenheit: bool) {
    let mut board = circle_board(scale, BOARD);
    board.settings.language = language.into();
    board.settings.temperature_unit = if fahrenheit { "fahrenheit" } else { "celsius" }.into();
    let mut weather = panel_snapshot(fahrenheit);
    // Two signs and three digits are the longest there are.
    weather.apparent_temperature = Some(if fahrenheit { 104.0 } else { -12.0 });
    board.snapshot = Some(weather);
    for size in SIZES {
        if size.x > 1300.0 && scale > 1.25 {
            continue;
        }
        board.size = size;
        for panel in [None].into_iter().chain(Tool::ALL.map(Some)) {
            board.view.state.panel = panel;
            let texts = panel_texts(&board.settle());
            let place = format!("{language} {scale} {size:?} {panel:?}");
            if panel.is_none() {
                // The city, five labels, four lines in the middle, four pills.
                assert_eq!(texts.len(), 14, "{place}: {texts:?}");
            }
            check_places(&texts, &place);
        }
    }
}

/// Every weather that the providers know fits into the middle.
#[test]
fn every_condition_fits_into_the_middle() {
    let codes = [
        0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82, 85,
        86, 95, 96, 99,
    ];
    for language in ["vi", "en"] {
        let mut board = circle_board(1.25, SIZES[0]);
        board.settings.language = language.into();
        for size in [SIZES[0], BOARD] {
            board.size = size;
            for code in codes {
                let mut weather = panel_snapshot(false);
                weather.weather_code = Some(code);
                board.snapshot = Some(weather);
                for (text, ..) in panel_texts(&board.settle()) {
                    assert!(!text.contains('…'), "{language} {size:?} {code}: {text}");
                }
            }
        }
    }
}

#[test]
fn circle_fills_the_window_up_to_its_round_corners() {
    std::thread::scope(|threads| {
        for (index, size) in SIZES.into_iter().enumerate() {
            threads.spawn(move || {
                let mut board = circle_board(1.25, size);
                board.maximized = index == 7;
                for (step, code) in [0, 65, 73, 45].into_iter().enumerate() {
                    let mut weather = panel_snapshot(false);
                    weather.weather_code = Some(code);
                    set_clock(&mut weather, [12.0, 17.8, 9.0, 22.0][step]);
                    board.snapshot = Some(weather);
                    board.view.state.panel = [None, Some(Tool::Hourly)][step % 2];
                    let output = board.settle();
                    check_edges(&board, output, &format!("circle {size:?} {code}"));
                }
            });
        }
    });
}

/// Sun and moon follow the clock without jumps, and stay clear of the buttons in
/// the header and of the pills.
#[test]
fn sun_and_moon_cross_the_sky_beside_the_ring() {
    for size in SIZES {
        let area = window(size);
        let header = panel_layout(area).header;
        let pills = pill_places(area, &Wheel::new(area));
        let mut before: Option<[Option<Pos2>; 2]> = None;
        for minute in 0..24 * 60 {
            let hour = minute as f64 / 60.0;
            let places = sky_places(area, &sky_at(hour));
            if (6.5..17.5).contains(&hour) {
                assert!(places[0].is_some(), "{hour}: no sun");
            }
            if !(5.0..19.0).contains(&hour) {
                assert!(places[0].is_none() && places[1].is_some(), "{hour}");
            }
            let moon = places[1].filter(|_| !(5.8..18.2).contains(&hour));
            for place in [places[0], moon].into_iter().flatten() {
                assert!(place.y > header.bottom(), "{size:?} {hour} {place:?}");
            }
            if let Some(moon) = moon {
                assert!(area.contains(moon), "{size:?} {hour} {moon:?}");
                let free = pills.iter().all(|pill| !pill.expand(6.0).contains(moon));
                assert!(free, "{size:?} {hour}: the moon behind a pill");
            }
            if let Some(before) = before {
                for (from, to) in before.into_iter().zip(places) {
                    if let (Some(from), Some(to)) = (from, to) {
                        let far = from.distance(to) / area.width();
                        // The quick way past the middle of the sky.
                        assert!(far < 0.03, "{size:?} {hour}: {from:?} {to:?}");
                    }
                }
            }
            before = Some(places);
        }
        // Around the sunset both can be seen, on opposite sides.
        let [sun, moon] = sky_places(area, &sky_at(17.75)).map(Option::unwrap);
        assert!(sun.x > area.center().x && moon.x < area.center().x);
        assert!(sun.y > moon.y);
    }
}

#[test]
fn circle_shows_the_clock_and_weather_of_the_selected_city() {
    let mut board = circle_board(1.25, BOARD);
    let picture = |board: &Board| {
        let mut canvas = Canvas::new(BOARD, 0.5);
        canvas.font = egui::ColorImage::filled([1, 1], Color32::WHITE);
        let clip = Rect::from_min_size(Pos2::ZERO, BOARD);
        for part in board.ctx.tessellate(board.settle().shapes, 1.25) {
            if let egui::epaint::Primitive::Mesh(mesh) = &part.primitive {
                canvas.draw(mesh, &[part.clip_rect.intersect(clip)]);
            }
        }
        let light = |pixel: &[f32; 4]| pixel[0] + pixel[1] + pixel[2];
        canvas.pixels.iter().map(light).sum::<f32>() / canvas.pixels.len() as f32
    };
    let mut light = |hour: f64, code: u8| {
        let mut weather = panel_snapshot(false);
        weather.weather_code = Some(code);
        set_clock(&mut weather, hour);
        board.snapshot = Some(weather);
        picture(&board)
    };
    let (noon, dusk, night) = (light(12.0, 0), light(18.0, 0), light(23.0, 0));
    assert!(
        noon > dusk * 1.1 && dusk > night * 1.3,
        "{noon} {dusk} {night}"
    );
    assert!(light(12.0, 95) < noon * 0.8, "a storm is dark");
}

#[test]
fn circle_survives_missing_data_and_tiny_windows() {
    let full = panel_snapshot(false);
    let mut stale = full.clone();
    stale.updated_at -= chrono::Duration::days(3);
    let mut empty = full.clone();
    empty.hourly.clear();
    empty.daily.clear();
    empty.wind_direction = None;
    empty.uv_index = None;
    empty.wind_speed = Some(f64::NAN);
    empty.apparent_temperature = Some(f64::NAN);
    let mut board = circle_board(1.25, BOARD);
    for snapshot in [None, Some(full), Some(stale), Some(empty)] {
        board.snapshot = snapshot;
        for size in [
            vec2(0.8, 0.8),
            Vec2::from(PANEL_MIN_SIZE),
            vec2(600.0, 420.0),
        ] {
            board.size = size;
            for panel in [None].into_iter().chain(Tool::ALL.map(Some)) {
                board.view.state.panel = panel;
                board.settle();
            }
        }
    }
}

/// The panels pick, search and change what is saved. Only a leaving one takes no
/// input.
#[test]
fn circle_panels_change_real_settings_and_cities() {
    let mut board = circle_board(1.25, BOARD);
    let find = |board: &Board, label: &str| {
        let texts = panel_texts(&board.settle()).into_iter();
        let texts: Vec<_> = texts.map(|(text, rect, _)| (text, rect)).collect();
        find_text(&texts, label)
    };
    board.view.state.panel = Some(Tool::Cities);
    let tokyo = find(&board, "Tokyo");
    assert_eq!(board.click(tokyo).1.city, Some(1));
    find(&board, "Dùng vị trí của tôi");

    board.view.state.panel = Some(Tool::Settings);
    let classic = find(&board, "Cổ điển");
    board.click(classic);
    let draft = |board: &Board| board.editors.borrow().settings.draft.clone();
    assert_eq!(draft(&board).board_style, "classic");
    let circle = find(&board, "Vòng tròn");
    board.click(circle);
    assert_eq!(draft(&board).board_style, "circle");
    find(&board, "Lưu");
    let texts = panel_texts(&board.settle());
    assert!(!texts.iter().any(|(text, ..)| text.contains("Tokyo")));

    let point = find(&board, "°F");
    board.view.animate = true;
    for time in [1.0, 1.5, 2.0] {
        board.time.set(Some(time));
        board.pass(Vec::new());
    }
    board.view.state.panel = None;
    for (step, event) in click_events(point).into_iter().enumerate() {
        board.time.set(Some(2.001 + step as f64 * 0.001));
        board.pass(vec![event]);
    }
    assert_eq!(draft(&board).temperature_unit, "celsius");
}

/// The snow for a temperature of the air and a weather code.
fn snow_at(temperature: f64, fahrenheit: bool, code: u8) -> Snow {
    let mut weather = panel_snapshot(fahrenheit);
    weather.current_temperature = temperature;
    weather.weather_code = Some(code);
    let scene = select_scene(&SceneInput::from_weather(&weather, weather.updated_at));
    snow_for(&weather, scene.sky)
}

#[test]
fn snow_begins_at_fifteen_degrees_celsius() {
    for (celsius, snow) in [
        (-20.0, Snow::Falling),
        (4.0, Snow::Falling),
        (14.9, Snow::Falling),
        (15.0, Snow::Falling),
        (15.1, Snow::None),
        (24.0, Snow::None),
    ] {
        for code in [0, 1, 2, 3, 45, 48] {
            assert_eq!(snow_at(celsius, false, code), snow, "{celsius} {code}");
        }
    }
    // The unit that is shown changes nothing: 59 °F are 15 °C.
    for (fahrenheit, snow) in [
        (15.0, Snow::Falling),
        (39.2, Snow::Falling),
        (59.0, Snow::Falling),
        (59.18, Snow::None),
        (75.0, Snow::None),
    ] {
        assert_eq!(snow_at(fahrenheit, true, 0), snow, "{fahrenheit} °F");
    }
    // Neither does what it feels like.
    let mut weather = panel_snapshot(false);
    for (air, feels, snow) in [(16.0, 5.0, Snow::None), (14.0, 22.0, Snow::Falling)] {
        weather.current_temperature = air;
        weather.apparent_temperature = Some(feels);
        assert_eq!(snow_for(&weather, Sky::Clear), snow, "{air} {feels}");
    }
    // Without a temperature there is no snow, except when it really snows.
    for missing in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        weather.current_temperature = missing;
        assert_eq!(snow_for(&weather, Sky::Clear), Snow::None);
        assert_eq!(snow_for(&weather, Sky::Snow), Snow::Falling);
    }
    assert_eq!(snow_at(19.0, false, 73), Snow::Falling);
}

/// Points of the drawings that are made of nothing but white: the flakes.
fn flakes_on(board: &Board) -> Vec<Pos2> {
    let shapes = board.pass(Vec::new()).2.shapes.into_iter();
    shapes
        .filter_map(|shape| match shape.shape {
            egui::Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .filter(|mesh| {
            let white = |color: Color32| color.r() == color.a() && color.b() == color.a();
            mesh.vertices.len() > 400 && mesh.vertices.iter().all(|vertex| white(vertex.color))
        })
        .flat_map(|mesh| {
            mesh.vertices
                .iter()
                .map(|vertex| vertex.pos)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn rain_and_snow_never_fall_together() {
    let codes = [51, 55, 61, 63, 65, 66, 80, 81, 82, 95, 96, 99];
    for code in codes {
        assert_eq!(snow_at(4.0, false, code), Snow::Thin, "{code}");
        assert_eq!(snow_at(15.1, false, code), Snow::None, "{code}");
    }
    for animate in [true, false] {
        for (celsius, code, falling) in [
            (4.0, 0, true),
            (15.0, 0, true),
            (15.1, 0, false),
            (4.0, 45, true),
            (4.0, 73, true),
            (4.0, 51, false),
            (4.0, 65, false),
            (4.0, 95, false),
        ] {
            let mut board = circle_board(1.25, BOARD);
            board.view.animate = animate;
            let mut weather = panel_snapshot(false);
            weather.current_temperature = celsius;
            weather.weather_code = Some(code);
            board.snapshot = Some(weather);
            let flakes = flakes_on(&board).len();
            assert_eq!(flakes > 1000, falling, "{celsius} {code}: {flakes}");
            assert!(falling || flakes == 0, "{celsius} {code}: {flakes}");
        }
    }
}

/// Snow goes on falling behind an open panel. Without animations the flakes are
/// there as well, but stand still.
#[test]
fn snow_stays_behind_the_panel_and_stands_still_with_less_motion() {
    for animate in [true, false] {
        let mut board = circle_board(1.25, BOARD);
        board.view.animate = animate;
        let mut weather = panel_snapshot(false);
        weather.current_temperature = 4.0;
        weather.weather_code = Some(0);
        board.snapshot = Some(weather);
        for (start, panel) in [(1.0, None), (20.0, Some(Tool::Hourly))] {
            board.view.state.panel = panel;
            let at = |time: f64| {
                board.time.set(Some(time));
                flakes_on(&board)
            };
            at(start);
            let (one, other) = (at(start + 1.0), at(start + 2.0));
            assert!(one.len() > 1000, "{animate} {panel:?}: {}", one.len());
            assert_eq!(one != other, animate, "{panel:?}");
        }
    }
}

#[test]
fn flakes_drift_gently_with_the_wind() {
    let slant = |speed: Option<f64>, from: Option<f64>| {
        let mut weather = panel_snapshot(false);
        (weather.wind_speed, weather.wind_direction) = (speed, from);
        flake_slant(&weather)
    };
    // Wind from the west blows to the right, that from the east to the left.
    assert!(slant(Some(12.0), Some(270.0)) > 0.05);
    assert!(slant(Some(12.0), Some(90.0)) < -0.05);
    assert!(slant(Some(12.0), Some(180.0)).abs() < 1e-6);
    // A gale is no blizzard.
    assert!(slant(Some(140.0), Some(270.0)) <= 0.281);
    for (speed, from) in [
        (None, Some(90.0)),
        (Some(20.0), None),
        (Some(f64::NAN), Some(90.0)),
    ] {
        assert_eq!(slant(speed, from), 0.0);
    }
}
