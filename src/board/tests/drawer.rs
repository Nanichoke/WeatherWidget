//! Settings of the classic board, which are a drawer in the board itself.

use super::*;

/// The classic board with its open drawer.
fn board_with_drawer(scale: f32, size: Vec2) -> Board {
    let mut board = Board::new(scale);
    board.classic = true;
    board.settings.board_style = "classic".into();
    board.size = size;
    board.view.state.panel = Some(Tool::Settings);
    board
}

/// Everything that was painted with and after the card of the drawer: its place,
/// and the visible texts and shapes on it.
type Painted = (Rect, Vec<(String, Rect)>, Vec<(egui::Shape, Rect)>);

/// None for an empty text, too.
fn visible_part(clipped: &egui::epaint::ClippedShape) -> Option<Rect> {
    if matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text().is_empty()) {
        return None;
    }
    let seen = clipped.shape.visual_bounding_rect();
    Some(seen.intersect(clipped.clip_rect)).filter(Rect::is_positive)
}

fn painted(output: &egui::FullOutput, size: Vec2) -> Option<Painted> {
    let mut shapes = output.shapes.iter().skip_while(|clipped| {
        !matches!(&clipped.shape, egui::Shape::Rect(rect)
            if rect.corner_radius == egui::CornerRadius::same(16)
                && (rect.rect.bottom() - (size.y - 12.0)).abs() < 1.0)
    });
    let card = shapes.next()?.shape.visual_bounding_rect();
    let mut texts = Vec::new();
    let mut others = Vec::new();
    for clipped in shapes {
        let Some(seen) = visible_part(clipped) else {
            continue;
        };
        if let egui::Shape::Text(text) = &clipped.shape {
            texts.push((text.galley.text().to_owned(), seen));
        } else {
            others.push((clipped.shape.clone(), seen));
        }
    }
    Some((card, texts, others))
}

fn gear(size: Vec2) -> Pos2 {
    let step = ROUND_BUTTON_SIZE + ROUND_BUTTON_GAP;
    panel_layout(window(size)).header.right_center()
        - vec2(ROUND_BUTTON_SIZE / 2.0 + step * 3.0, 0.0)
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn the_gear_opens_and_closes_settings_in_the_board() {
    let mut board = board_with_drawer(1.25, BOARD);
    let toggles = PanelActions {
        open_settings: true,
        ..PanelActions::default()
    };
    for showing in [false, true] {
        board.view.state.panel = showing.then_some(Tool::Settings);
        let output = board.settle();
        assert_eq!(painted(&output, board.size).is_some(), showing);
        // There is no window besides the board.
        let windows: Vec<_> = output.viewport_output.keys().copied().collect();
        assert_eq!(windows, [egui::ViewportId::ROOT]);
        // Neither the open drawer nor the board asks for frames, once the last
        // button has faded.
        for _ in 0..40 {
            board.pass(Vec::new());
        }
        let output = board.pass(Vec::new()).2;
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(delay > Duration::from_secs(1), "{delay:?}");
        // The app toggles the drawer on both clicks.
        let (actions, asked) = board.click(gear(BOARD));
        assert_eq!((actions, asked), (toggles, BoardActions::default()));
    }
    let (card, ..) = painted(&board.settle(), board.size).unwrap();
    let (actions, asked) = board.click(card.right_top() + vec2(-26.0, 22.0));
    assert!(asked.close_panel && asked.tool.is_none());
    // Neither the board nor the drawer behind the click does anything else.
    assert_eq!(actions, PanelActions::default());
    assert!(board.asked.try_recv().is_err());
}

/// The forecast stays seen at the left, and the drawer stays in the board, in all
/// sizes and scales.
#[test]
fn the_drawer_stays_inside_the_board() {
    std::thread::scope(|threads| {
        for (scale, language) in [(1.0, "vi"), (1.25, "en"), (1.5, "vi"), (2.0, "en")] {
            threads.spawn(move || {
                // The last one is the whole of a small screen.
                for size in SIZES.into_iter().chain([vec2(640.0, 400.0)]) {
                    let place = format!("{language} {scale} {size:?}");
                    let mut board = board_with_drawer(scale, size);
                    board.settings.language = language.into();
                    let output = board.settle();
                    let (card, texts, shapes) = painted(&output, board.size).expect("a drawer");
                    let layout = panel_layout(window(size));
                    let room = window(size).shrink(10.0);
                    assert!(room.contains_rect(card.shrink(0.5)), "{place} {card:?}");
                    assert!(card.top() >= layout.header.bottom() - 0.5, "{place}");
                    let share = card.width() / size.x;
                    assert!(share <= 0.71, "{place} {share}");
                    if size == BOARD {
                        assert!((0.38..=0.45).contains(&share), "{share}");
                    }

                    for (text, rect) in &texts {
                        assert!(card.contains_rect(*rect), "{place} '{text}' {rect:?}");
                        assert!(!text.contains('…'), "{place} '{text}'");
                    }
                    for (index, (text, rect)) in texts.iter().enumerate() {
                        for (other, other_rect) in &texts[index + 1..] {
                            let both = rect.intersect(*other_rect);
                            let apart = both.width() <= 1.0 || both.height() <= 1.0;
                            assert!(apart, "{place} '{text}' over '{other}'");
                        }
                    }
                    for (shape, rect) in &shapes {
                        assert!(card.expand(1.0).contains_rect(*rect), "{place} {shape:?}");
                    }
                    // Save is always there, below everything that scrolls.
                    let [title, save] = [("Cài đặt", "Lưu"), ("Settings", "Save")]
                        [usize::from(language == "en")]
                    .into();
                    let find = |label: &str| {
                        let mut found = texts.iter().filter(|(text, _)| text == label);
                        found.next().unwrap_or_else(|| panic!("{place} {label}")).1
                    };
                    assert!(find(title).top() < card.top() + 30.0);
                    let save = find(save);
                    assert!(texts.iter().all(|(_, rect)| rect.bottom() <= save.bottom()));
                    board.click(save.center());
                    let asked = board.asked.try_recv();
                    assert!(matches!(asked, Ok(SettingsAction::Save(_))), "{place}");
                }
            });
        }
    });
}

#[test]
fn a_long_list_scrolls_in_the_drawer_only() {
    for size in [SIZES[0], BOARD, SIZES[4]] {
        let mut board = board_with_drawer(1.25, size);
        for index in 0..40 {
            let city = place(&format!("Nơi số {index}"), "Việt Nam", None);
            board.settings.cities.push(city);
        }
        let output = board.settle();
        let hours = |output: &egui::FullOutput| -> Vec<Rect> {
            let texts = panel_texts(output).into_iter();
            texts
                .filter(|(text, ..)| text.ends_with(":00"))
                .map(|(_, rect, _)| rect)
                .collect()
        };
        let find = |output: &egui::FullOutput, label: &str| {
            let texts = painted(output, size).unwrap().1;
            texts
                .into_iter()
                .find(|(text, _)| text.contains(label))
                .map(|(_, rect)| rect)
        };
        // It opens at its top, not at the shown city.
        assert!(find(&output, "Ngôn ngữ").is_some() || find(&output, "English").is_some());
        assert!(find(&output, "số 39").is_none());
        let save = find(&output, "Lưu").filter(|rect| rect.height() > 5.0);
        let card = painted(&output, board.size).unwrap().0;
        board.pass(vec![egui::Event::PointerMoved(card.center())]);
        let wheel = || egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -400.0),
            modifiers: egui::Modifiers::NONE,
        };
        for _ in 0..80 {
            board.pass(vec![wheel()]);
        }
        let output = board.settle();
        // The start of the list, or what is below it, is there now.
        assert!(
            find(&output, "Khởi động cùng Windows").is_some(),
            "{size:?}"
        );
        assert!(find(&output, "English").is_none());
        assert_eq!(hours(&output), hours(&board_hours(size)), "{size:?}");
        let bottom = |rect: Option<Rect>| rect.map(|rect| rect.bottom());
        assert!(save.is_some());
        let last = painted(&output, board.size).unwrap().1;
        let last = last.iter().filter(|(text, _)| text == "Lưu").last();
        assert!(last.is_some_and(|(_, rect)| rect.bottom() <= card.bottom()));
        assert!(bottom(save).is_some_and(|bottom| bottom <= card.bottom()));
        // The last city can be removed there.
        let row = find(&output, "số 39").expect("the last city");
        let scroll = pos2(card.right() - 30.0, row.center().y);
        board.click(scroll);
        let editor = &board.editors.borrow().settings;
        assert_eq!(editor.draft.list.cities.len(), 42);
        assert!(editor.status.contains("số 39"), "{}", editor.status);
    }
}

/// The same board without any scrolling.
fn board_hours(size: Vec2) -> egui::FullOutput {
    board_with_drawer(1.25, size).settle()
}

#[test]
fn the_board_moves_beside_the_drawer_but_not_through_it() {
    let board = board_with_drawer(1.25, BOARD);
    let card = painted(&board.settle(), board.size).unwrap().0;
    let layout = panel_layout(window(BOARD));
    for point in [
        pos2(layout.header.left() + 120.0, layout.header.center().y),
        layout.current.center_top() + vec2(0.0, 40.0),
        pos2(6.0, 240.0),
    ] {
        assert!(board.click(point).0.drag, "{point:?}");
    }
    for point in [
        card.left_top() + vec2(3.0, 60.0),
        card.center_top() + vec2(0.0, 20.0),
        card.left_bottom() + vec2(6.0, -6.0),
        card.right_bottom() - vec2(5.0, 5.0),
    ] {
        let (actions, asked) = board.click(point);
        assert!(!actions.drag, "{point:?}");
        assert_eq!((actions.maximize, asked.close_panel), (false, false));
    }

    // Without a forecast there is a button to Settings, which lies partly behind
    // the drawer. It opens them, and must not close them again.
    let mut board = board_with_drawer(1.25, BOARD);
    board.snapshot = None;
    for showing in [false, true] {
        board.view.state.panel = showing.then_some(Tool::Settings);
        let texts = panel_texts(&board.settle());
        let button = texts.iter().find(|(text, ..)| text == "Mở Cài đặt");
        let point = button.unwrap().1.left_center() + vec2(3.0, 0.0);
        assert_eq!(board.click(point).0.open_settings, !showing);
    }
}

/// The offer of an update has buttons, which must not lie behind the drawer.
#[test]
fn the_footer_stays_beside_the_drawer() {
    let version = update::Version::parse("10.20.30").unwrap();
    for (language, footer) in LONG_FOOTERS {
        for size in SIZES {
            for update in [None, Some((version, false)), Some((version, true))] {
                let mut board = board_with_drawer(1.25, size);
                board.settings.language = language.into();
                board.footer = footer.into();
                board.update = update;
                let output = board.settle();
                let card = painted(&output, size).unwrap().0;
                let line = panel_layout(window(size)).footer;
                let texts: Vec<_> = panel_texts(&output)
                    .into_iter()
                    .filter(|(_, rect, _)| line.contains(rect.center()))
                    .filter(|(_, rect, _)| !card.contains(rect.center()))
                    .collect();
                assert!(!texts.is_empty(), "{size:?}");
                for (index, (text, rect, _)) in texts.iter().enumerate() {
                    assert!(rect.left() > 10.0 && rect.right() < card.left(), "'{text}'");
                    for (other, other_rect, _) in &texts[index + 1..] {
                        assert!(!rect.intersects(*other_rect), "'{text}' over '{other}'");
                    }
                }
                let offered = texts.iter().any(|(text, ..)| text.contains("10.20.30"));
                assert_eq!(offered, update.is_some() && size.x > 1000.0, "{size:?}");
                // Back as soon as the drawer is closed.
                board.view.state.panel = None;
                let texts = panel_texts(&board.settle());
                let offered = texts.iter().any(|(text, ..)| text.contains("10.20.30"));
                assert_eq!(offered, update.is_some());
            }
        }
    }
}

#[test]
fn the_keyboard_reaches_everything_and_comes_back_to_the_gear() {
    let mut board = board_with_drawer(1.25, SIZES[0]);
    let focused = |board: &Board| {
        let id = board.ctx.memory(|memory| memory.focused())?;
        board.ctx.read_response(id).map(|response| response.rect)
    };
    // The form glides to what gets the keyboard.
    let scrolled = |board: &Board| {
        for _ in 0..30 {
            board.pass(Vec::new());
        }
    };
    let output = board.settle();
    let card = painted(&output, board.size).unwrap().0;
    let texts = painted(&output, board.size).unwrap().1;
    let unit = texts.iter().find(|(text, _)| text == "°F").unwrap().1;

    // Typing, with marks, goes into the search field and stays there while the
    // form is scrolled to it.
    let mut stops: Vec<Pos2> = Vec::new();
    let mut typed = false;
    for _ in 0..60 {
        board.pass(vec![key(egui::Key::Tab)]);
        scrolled(&board);
        let Some(rect) = focused(&board) else {
            continue;
        };
        if card.contains(rect.center()) {
            stops.push(rect.center());
            if rect.expand(4.0).contains(unit.center()) {
                board.pass(vec![key(egui::Key::Space)]);
            }
            if rect.width() > 150.0 && !typed {
                board.pass(vec![egui::Event::Text("Đà Nẵ".into())]);
                board.pass(vec![egui::Event::Text("ng".into())]);
                typed = board.editors.borrow().settings.search_query == "Đà Nẵng";
            }
        }
        // What has the keyboard is never out of sight.
        assert!(window(SIZES[0]).contains_rect(rect), "{rect:?}");
    }
    assert!(typed);
    let draft = board.editors.borrow().settings.draft.clone();
    assert_eq!(draft.temperature_unit, "fahrenheit");
    // Close, the choices, the field, Search, the cities, location, start, Save.
    assert!(stops.len() >= 17, "{} {stops:?}", stops.len());

    // Closed with Esc: the keyboard is back at the gear, and opens it again.
    while focused(&board).is_none_or(|rect| !card.contains(rect.center())) {
        board.pass(vec![key(egui::Key::Tab)]);
        board.settle();
    }
    board.view.state.panel = None;
    board.pass(vec![key(egui::Key::Escape)]);
    board.settle();
    let rect = focused(&board).expect("something has the keyboard");
    assert!(rect.contains(gear(SIZES[0])), "{rect:?}");
    assert!(board.pass(vec![key(egui::Key::Enter)]).0.open_settings);
}

/// It slides in within 180 to 240 ms and never leaves the board. A board that was
/// closed shows it in its first frame, and so does one with less motion.
#[test]
fn the_drawer_slides_in_and_out() {
    let mut board = board_with_drawer(1.25, BOARD);
    let left = |board: &Board, time: f64| {
        board.time.set(Some(time));
        let output = board.pass(Vec::new()).2;
        for clipped in &output.shapes {
            let seen = visible_part(clipped);
            assert!(
                seen.is_none_or(|seen| window(BOARD).expand(1.0).contains_rect(seen)),
                "{time} {:?} {:?}",
                clipped.shape,
                clipped.clip_rect
            );
        }
        // Nothing is painted any more at the very end.
        painted(&output, board.size)
            .map(|(card, ..)| card.left())
            .filter(|left| left.is_finite())
    };
    board.settle();
    let place = crate::board::drawer::place(window(BOARD)).left();
    let at_place = |seen: Option<f32>| seen.is_some_and(|seen| (seen - place).abs() < 1.0);
    assert!(at_place(left(&board, 1.0)));
    assert!(at_place(left(&board, 1.1)));

    board.view.animate = true;
    board.view.state.panel = None;
    left(&board, 1.2);
    let mut time = 1.2;
    let mut ways = Vec::new();
    for goal in [None, Some(Tool::Settings), None] {
        board.view.state.panel = goal;
        left(&board, time);
        let mut seen = Vec::new();
        for step in 1..=30 {
            let now = left(&board, time + step as f64 * 0.01);
            seen.push(now.unwrap_or(BOARD.x));
        }
        time += 0.3;
        ways.push(seen);
    }
    let [_, there, back] = &ways[..] else {
        unreachable!()
    };
    assert!(
        there.windows(2).all(|pair| pair[0] >= pair[1] - 0.01),
        "{there:?}"
    );
    assert!(
        back.windows(2).all(|pair| pair[0] <= pair[1] + 0.01),
        "{back:?}"
    );
    let arrived = there
        .iter()
        .position(|left| (left - place).abs() < 0.3)
        .unwrap();
    assert!((15..=24).contains(&arrived), "{arrived}: {there:?}");
    let gone = back.iter().position(|left| *left == BOARD.x).unwrap();
    assert!((17..=24).contains(&gone), "{gone}: {back:?}");

    // Closed for a while, then opened with Settings from the tray menu.
    board.view.state.panel = Some(Tool::Settings);
    assert!(at_place(left(&board, time + 5.0)));
    // Less motion in Windows.
    board.view.animate = false;
    board.view.state.panel = None;
    assert_eq!(left(&board, time + 5.1), None);
    board.view.state.panel = Some(Tool::Settings);
    assert!(at_place(left(&board, time + 5.2)));
}

/// On its way out it is a picture: it takes no clicks.
#[test]
fn a_leaving_drawer_takes_no_input() {
    let mut board = board_with_drawer(1.25, BOARD);
    board.view.animate = true;
    for time in [1.0, 1.5, 2.0] {
        board.time.set(Some(time));
        board.pass(Vec::new());
    }
    let texts = painted(&board.pass(Vec::new()).2, board.size).unwrap().1;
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
// The app behind it
// ---------------------------------------------------------------------------

#[test]
fn a_draft_is_shown_at_once_but_only_kept_by_save() {
    let mut test = TestApp::new("drawer-draft", "classic");
    let ctx = test.ctx.clone();
    let before = test.app.settings.clone();
    test.app.toggle_board_panel(&ctx, Tool::Settings);
    test.frame();
    assert!(!test.app.circle_board());
    let draft = &mut test.app.board_editors.settings.draft;
    draft.board_style = "circle".into();
    draft.temperature_unit = "fahrenheit".into();
    // Choosing the circle shows it, with the same draft in its own panel.
    test.frame();
    assert!(test.app.circle_board());
    assert_eq!(test.app.tools.panel, Some(Tool::Settings));
    let draft = &test.app.board_editors.settings.draft;
    assert_eq!(draft.temperature_unit, "fahrenheit");
    // Closed without Save: as before.
    assert!(test.app.escape_inside_board(&ctx));
    test.frame();
    assert!(!test.app.circle_board());
    assert_eq!((&test.app.settings, &test.saved()), (&before, &before));
    test.app.toggle_board_panel(&ctx, Tool::Settings);
    test.frame();
    let draft = &test.app.board_editors.settings.draft;
    assert_eq!(draft.board_style, "classic");
    assert_eq!(draft.temperature_unit, "celsius");
}

#[test]
fn saving_closes_the_drawer_and_changes_the_style() {
    for style in ["classic", "circle"] {
        let mut test = TestApp::new(&format!("drawer-save-{style}"), "classic");
        let ctx = test.ctx.clone();
        test.app.toggle_board_panel(&ctx, Tool::Settings);
        test.frame();
        let editor = &mut test.app.board_editors.settings;
        editor.add_city(SavedCity::from_search(&osaka()), None);
        assert!(editor.draft.list.remove(1));
        editor.draft.board_style = style.into();
        editor.draft.theme = "light".into();
        let draft = editor.draft.clone();
        // Nothing of it is saved before.
        assert_eq!(test.cities(), ["Hà Nội", "Tokyo"]);
        test.ask(SettingsAction::Save(draft));
        assert_eq!(test.cities(), ["Hà Nội", "Osaka"]);
        let saved = test.saved();
        assert_eq!((&*saved.board_style, &*saved.theme), (style, "light"));
        assert_eq!(test.app.tools.panel, None);
        assert!(!test.app.board_editors.settings.open);
        assert_eq!(test.app.circle_board(), style == "circle");
    }
}

#[test]
fn the_draft_follows_the_city_that_is_chosen_meanwhile() {
    let mut test = TestApp::new("drawer-city", "classic");
    let ctx = test.ctx.clone();
    test.app.toggle_board_panel(&ctx, Tool::Settings);
    test.frame();
    let tokyo = test.app.settings.cities[1].clone();
    test.app.select_city(&ctx, &tokyo);
    test.frame();
    assert!(test.app.board_editors.settings.open);
    let draft = test.app.board_editors.settings.draft.clone();
    test.ask(SettingsAction::Save(draft));
    assert_eq!(test.saved().city, "Tokyo");

    // Search results and the location go to the draft as well.
    test.app.toggle_board_panel(&ctx, Tool::Settings);
    test.frame();
    let generation = test.app.board_editors.settings.search_generation;
    let place = EditorPlace::Settings;
    for event in [
        SettingsEvent::SearchFinished {
            place,
            generation,
            result: Ok(vec![osaka()]),
        },
        SettingsEvent::LocationFinished {
            place,
            result: Ok(weather::DetectedLocation {
                city: "Đà Nẵng".into(),
                country: "Việt Nam".into(),
                latitude: 16.07,
                longitude: 108.21,
                status: String::new(),
            }),
        },
    ] {
        test.app.settings_event_tx.send(event).unwrap();
        test.app.process_settings_events(&ctx);
        if test.app.board_editors.settings.draft.list.cities.len() == 2 {
            assert_eq!(test.app.board_editors.settings.results.len(), 1);
        }
    }
    let draft = &test.app.board_editors.settings.draft;
    assert_eq!(draft.list.cities.len(), 3);
    assert_eq!(test.cities().len(), 2);
}

#[test]
fn a_failed_save_keeps_the_drawer_and_says_why() {
    let mut test = TestApp::new("drawer-empty", "classic");
    let ctx = test.ctx.clone();
    test.app.settings.set_city_list(CityList::default());
    save_settings_file(&test.app.settings_path, &test.app.settings).unwrap();
    // Without a city its name leads to Settings.
    test.app.toggle_city_menu(&ctx);
    test.frame();
    assert_eq!(test.app.tools.panel, Some(Tool::Settings));
    let draft = test.app.board_editors.settings.draft.clone();
    test.ask(SettingsAction::Save(draft));
    assert_eq!(test.app.tools.panel, Some(Tool::Settings));
    let editor = &test.app.board_editors.settings;
    assert!(editor.status_is_error && editor.status.contains("thêm một thành phố"));
}
