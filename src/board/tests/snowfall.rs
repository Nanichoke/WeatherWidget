//! Snow goes on falling while cities, weather and panels change.

use super::wheel::circle_board;
use super::*;
use crate::board::art::vista::Flakes;
use crate::board::circle::{Clock, SEEN};

/// Seconds between two frames, as while it snows.
const FRAME: f64 = 0.04;

fn weather(celsius: f64, code: u8, wind: (f64, f64)) -> WeatherSnapshot {
    let mut weather = panel_snapshot(false);
    weather.current_temperature = celsius;
    weather.apparent_temperature = Some(celsius - 2.0);
    weather.weather_code = Some(code);
    (weather.wind_speed, weather.wind_direction) = (Some(wind.0), Some(wind.1));
    weather
}

/// A moving board on which it has snowed for some seconds.
fn snowy_board() -> Board {
    let mut board = circle_board(1.0, BOARD);
    board.view.animate = true;
    board.snapshot = Some(weather(4.0, 0, (12.0, 90.0)));
    board.time.set(Some(100.0));
    for _ in 0..60 {
        frame(&board, FRAME);
    }
    board
}

fn frame(board: &Board, seconds: f64) -> Flakes {
    board.time.set(board.time.get().map(|time| time + seconds));
    board.pass(Vec::new());
    seen(board).0
}

fn seen(board: &Board) -> (Flakes, Option<Scenery>) {
    let seen = board.ctx.data(|data| data.get_temp(egui::Id::new(SEEN)));
    seen.expect("a frame of the circle")
}

/// The longest ways to the side and down of a flake that is seen before and
/// after, and the shortest one down.
fn ways(from: &Flakes, to: &Flakes) -> (f32, f32, f32) {
    let mut ways = (0.0_f32, 0.0_f32, f32::MAX);
    for ((from, radius), (to, _)) in from.places(BOARD).into_iter().zip(to.places(BOARD)) {
        let area = Rect::from_min_size(Pos2::ZERO, BOARD).expand(radius);
        if area.contains(from) && area.contains(to) {
            let way = to - from;
            ways.0 = ways.0.max(way.x.abs());
            ways.1 = ways.1.max(way.y);
            ways.2 = ways.2.min(way.y);
        }
    }
    ways
}

/// Waits for the drawings of the other thread and for the end of the fade.
/// Every frame on the way goes to `each`, with the flakes before and after.
fn change(board: &Board, mut each: impl FnMut(&Flakes, &Flakes)) {
    let start = Instant::now();
    let mut before = seen(board).0;
    let mut calm = 0;
    // Many frames may pass while a slow test build draws.
    while calm < 30 {
        assert!(start.elapsed() < Duration::from_secs(60), "never settled");
        let now = frame(board, FRAME);
        each(&before, &now);
        before = now;
        calm = match seen(board).1 {
            Some(_) if board.shows_its_weather() => calm + 1,
            _ => 0,
        };
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Board {
    fn shows_its_weather(&self) -> bool {
        let Some((scenery, weather)) = seen(self).1.zip(self.snapshot.as_ref()) else {
            return self.snapshot.is_none();
        };
        let scene = select_scene(&SceneInput::from_weather(weather, weather.updated_at));
        (scenery.scene.sky, scenery.scene.climate) == (scene.sky, scene.climate)
            && scenery.snow == circle::snow_for(weather, scene.sky)
    }
}

#[test]
fn flakes_go_on_through_other_cities_and_new_weather() {
    let mut board = snowy_board();
    let gale = weather(-3.0, 73, (90.0, 270.0));
    let refreshed = weather(3.6, 1, (14.0, 100.0));
    let later = weather(8.0, 0, (5.0, 200.0));
    for (name, next) in [
        ("another city", Some(gale)),
        ("not loaded yet", None),
        ("loaded", Some(later)),
        ("a refresh", Some(refreshed)),
    ] {
        board.snapshot = next;
        change(&board, |from, to| {
            let (side, down, up) = ways(from, to);
            // As much as in any other frame, although the wind turns.
            assert!(side < 1.5, "{name}: {side} to the side");
            assert!(up > 0.3 && down < 3.5, "{name}: {up} to {down} down");
            assert_eq!(from.strong, 1.0, "{name}");
        });
    }
    // Panels change nothing either.
    let mut before = seen(&board).0;
    for panel in [Some(Tool::Cities), Some(Tool::Settings), None] {
        board.view.state.panel = panel;
        for _ in 0..12 {
            let now = frame(&board, FRAME);
            let (side, down, _) = ways(&before, &now);
            assert!(side < 1.5 && down < 3.5, "{panel:?}: {side} {down}");
            before = now;
        }
    }
}

/// Snow comes and goes slowly, and always with the same flakes at the places
/// they would have without it.
#[test]
fn fifteen_degrees_fade_the_snow_without_a_new_start() {
    let mut board = snowy_board();
    let other = snowy_board();
    for (celsius, end) in [(15.1, 0.0), (15.0, 1.0), (26.0, 0.0), (4.0, 1.0)] {
        board.snapshot = Some(weather(celsius, 0, (12.0, 90.0)));
        let (mut between, mut largest) = (0, 0.0_f32);
        change(&board, |from, to| {
            largest = largest.max((to.strong - from.strong).abs());
            between += (to.strong > 0.02 && to.strong < 0.98) as u32;
            let (side, down, _) = ways(from, to);
            assert!(side < 1.5 && down < 3.5, "{celsius}: {side} {down}");
            let never_changed = frame(&other, FRAME);
            assert_eq!(never_changed.places(BOARD), to.places(BOARD));
        });
        assert_eq!(seen(&board).0.strong, end, "{celsius}");
        assert!(between >= 8, "{celsius}: only {between} frames between");
        assert!(largest < 0.12, "{celsius}: a jump of {largest}");
    }
}

/// After a long frame, or when the window was away, the flakes go on from where
/// they were.
#[test]
fn a_long_frame_moves_the_flakes_no_further_than_a_short_one() {
    let board = snowy_board();
    for seconds in [0.08, 0.5, 0.9, 5.0, 3600.0, 86_400.0] {
        let before = seen(&board).0;
        let after = frame(&board, seconds);
        let step = (after.time - before.time) as f64;
        assert!(
            (step - Clock::LONGEST_STEP).abs() < 1e-3,
            "{seconds}: {step}"
        );
        let (side, down, up) = ways(&before, &after);
        assert!(
            side < 2.0 && up > 0.0 && down < 5.0,
            "{seconds}: {side} {down}"
        );
    }
    // Nor does a clock that goes back.
    let before = seen(&board).0;
    assert_eq!(frame(&board, -3.0).places(BOARD), before.places(BOARD));
    let (side, down, up) = ways(&before, &frame(&board, FRAME));
    assert!(side < 1.5 && up > 0.3 && down < 3.5, "{side} {down}");
}

/// A frame of a change paints two landscapes, but draws none.
#[test]
fn the_landscape_stays_until_the_next_one_is_drawn() {
    let mut board = snowy_board();
    let old = seen(&board).1.expect("settled");
    board.snapshot = Some(weather(31.0, 0, (12.0, 90.0)));
    frame(&board, FRAME);
    // In the first frame nothing has changed yet.
    let (flakes, now) = seen(&board);
    assert_eq!(flakes.strong, 1.0);
    assert_eq!(now.unwrap().snow, old.snow);
    assert_eq!(now.unwrap().scene.climate, old.scene.climate);
    change(&board, |_, _| {});
    assert_eq!(seen(&board).0.strong, 0.0);
    // Without weather it stays, too.
    board.snapshot = None;
    for _ in 0..40 {
        frame(&board, FRAME);
    }
    let kept = seen(&board).1.expect("settled");
    assert_eq!(kept.scene.climate, Climate::Hot);
}

/// Quickly from city to city: the last one is shown in the end.
#[test]
fn the_last_of_many_quick_changes_is_shown() {
    let mut board = snowy_board();
    let cities = [
        weather(-3.0, 73, (90.0, 270.0)),
        weather(31.0, 0, (12.0, 90.0)),
        weather(20.0, 65, (30.0, 180.0)),
        weather(9.0, 3, (12.0, 90.0)),
    ];
    let mut before = seen(&board).0;
    for step in 0..24 {
        board.snapshot = Some(cities[step % 4].clone());
        for _ in 0..2 {
            let now = frame(&board, FRAME);
            let (side, down, _) = ways(&before, &now);
            assert!(side < 1.5 && down < 3.5, "{step}: {side} {down}");
            assert!((now.strong - before.strong).abs() < 0.12, "{step}");
            before = now;
        }
    }
    change(&board, |_, _| {});
    assert!(board.shows_its_weather());
    assert_eq!(seen(&board).0.strong, 1.0);
}

#[test]
fn landscapes_change_at_once_with_less_motion() {
    let mut board = circle_board(1.0, BOARD);
    board.time.set(Some(5.0));
    for (celsius, strong) in [(4.0, 0.7), (26.0, 0.0), (15.0, 0.7), (15.1, 0.0)] {
        board.snapshot = Some(weather(celsius, 0, (12.0, 90.0)));
        assert_eq!(frame(&board, FRAME).strong, strong, "{celsius}");
        assert!(board.shows_its_weather(), "{celsius}");
    }
}

fn answer(test: &mut TestApp, generation: u64, city: usize, celsius: f64) {
    let settings = &test.app.settings;
    let mut fresh = load_cache(&city_cache_path(
        &test.app.cache_path,
        &settings.cities[city],
    ))
    .expect("a cache of the test");
    fresh.current_temperature = celsius;
    let sent = (generation, Ok(fresh), None);
    test.app.refresh_tx.send(sent).unwrap();
    test.app.process_refresh(&test.ctx);
}

/// The cached weather is there in the same frame. A late answer for the city
/// before is kept for that one, and is never shown for this one.
#[test]
fn late_weather_of_another_city_is_not_shown() {
    let mut test = TestApp::new("late-weather", "circle");
    let ctx = test.ctx.clone();
    let cities = test.app.settings.cities.clone();
    test.app.start_refresh(&ctx);
    let hanoi = test.app.refresh_generation;
    test.app.select_city(&ctx, &cities[1]);
    let tokyo = test.app.refresh_generation;
    assert_ne!(hanoi, tokyo);
    let shown = |test: &TestApp| test.app.snapshot.as_ref().unwrap().current_temperature;
    assert_eq!(shown(&test), 36.0, "from the cache");

    answer(&mut test, hanoi, 0, 11.0);
    assert_eq!(shown(&test), 36.0);
    assert!(test.app.refresh_in_flight, "still waiting for Tokyo");
    answer(&mut test, tokyo, 1, 5.0);
    assert_eq!(shown(&test), 5.0);
    assert!(!test.app.refresh_in_flight);
    // The late one is what is seen first on the way back.
    test.app.select_city(&ctx, &cities[0]);
    assert_eq!(shown(&test), 11.0);
    // An answer nobody has asked for.
    answer(&mut test, 9999, 1, -40.0);
    assert_eq!(shown(&test), 11.0);
}

/// Back and forth between two cities asks once for each of them.
#[test]
fn a_running_request_is_not_repeated() {
    let mut test = TestApp::new("one-request", "circle");
    let ctx = test.ctx.clone();
    let cities = test.app.settings.cities.clone();
    test.app.start_refresh(&ctx);
    let hanoi = test.app.refresh_generation;
    for step in 1..9 {
        test.app.select_city(&ctx, &cities[step % 2]);
        assert_eq!(test.app.refreshes.len(), 2, "{step}");
        assert!(test.app.refresh_in_flight);
    }
    assert_eq!(test.app.refresh_generation, hanoi);
    answer(&mut test, hanoi, 0, 12.5);
    assert_eq!(
        test.app.snapshot.as_ref().unwrap().current_temperature,
        12.5
    );
    assert_eq!(test.app.refreshes.len(), 1);
    // The answers have come: the next change asks again.
    let tokyo = test.app.refreshes[0].generation;
    answer(&mut test, tokyo, 1, 3.0);
    assert!(test.app.refreshes.is_empty());
    test.app.select_city(&ctx, &cities[1]);
    assert_eq!(test.app.refreshes.len(), 1);
}

/// Pictures from the last frame before a change of the city to the new
/// landscape: cargo test preview_switch -- --ignored
#[test]
#[ignore = "writes pictures to target/board-preview"]
fn preview_switch() {
    set_ui_appearance(false, Some(Color32::from_rgb(0, 120, 215)), None);
    let town = |celsius: f64, code: u8, hour: f64, wind| {
        let mut weather = weather(celsius, code, wind);
        set_clock(&mut weather, hour);
        weather
    };
    let tokyo = || town(4.0, 0, 20.5, (9.0, 200.0));
    std::thread::scope(|threads| {
        for (name, next) in [
            ("cold-cold", town(3.0, 3, 9.5, (18.0, 300.0))),
            ("cold-warm", town(31.0, 1, 13.0, (12.0, 120.0))),
        ] {
            threads.spawn(move || switch_pictures(name, tokyo(), next));
        }
    });
}

fn switch_pictures(name: &str, from: WeatherSnapshot, to: WeatherSnapshot) {
    let zoom = 1.25;
    let mut board = circle_board(zoom, BOARD);
    board.view.animate = true;
    board.location = "Tokyo".into();
    board.snapshot = Some(from);
    board.time.set(Some(100.0));
    let mut canvas = Canvas::new(BOARD, zoom);
    // Goes on by one frame, and writes it.
    let mut next = |board: &Board, file: Option<&str>| {
        board.time.set(board.time.get().map(|time| time + FRAME));
        let output = board.pass(Vec::new()).2;
        canvas.load_fonts(&output.textures_delta);
        let Some(file) = file else {
            return;
        };
        canvas.pixels.fill([0.0, 0.0, 0.0, 1.0]);
        for part in board.ctx.tessellate(output.shapes, zoom) {
            if let egui::epaint::Primitive::Mesh(mesh) = &part.primitive {
                canvas.draw(mesh, &[part.clip_rect]);
            }
        }
        canvas.save(&preview_folder().join(format!("switch-{name}-{file}.png")));
    };
    for _ in 0..60 {
        next(&board, None);
    }
    next(&board, Some("1-before"));
    board.snapshot = Some(to);
    board.location = "Sapporo".into();
    next(&board, Some("2-first-frame"));
    while seen(&board).1.is_some() {
        next(&board, None);
        std::thread::sleep(Duration::from_millis(5));
    }
    for step in 1..=30 {
        let file = match step {
            5 => Some("3-fade"),
            9 => Some("4-fade"),
            13 => Some("5-fade"),
            30 => Some("6-after"),
            _ => None,
        };
        next(&board, file);
    }
}
