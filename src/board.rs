//! The circle board: a ring of five tools in a landscape that follows the weather
//! and the clock of the shown city. This file has what the landscape is chosen by
//! and what the panels of the tools show, `circle` the board itself, `art` all of
//! the drawing. `drawer` has the Settings of the classic board.

use super::*;
use eframe::egui::{pos2, vec2, Color32, Pos2, Rect, Vec2};

mod art;
pub(crate) mod circle;
mod daylight;
pub(crate) mod drawer;

use daylight::Daylight;

// ---------------------------------------------------------------------------
// What the landscape shows. Pure functions of the weather, always in Celsius
// ---------------------------------------------------------------------------

/// What the felt temperature makes of the land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Climate {
    /// Up to 12 °C.
    Cold,
    Mild,
    /// Above 28 °C.
    Hot,
}

/// In order of priority: the first one that applies wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sky {
    Storm,
    Rain,
    /// Drizzle and slight rain.
    Drizzle,
    Snow,
    Fog,
    Wind,
    Cloudy,
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Scene {
    climate: Climate,
    sky: Sky,
    sun: Daylight,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SceneInput {
    feels_celsius: f64,
    code: Option<u8>,
    /// Used without a code, which old cache files do not have.
    kind: WeatherIconKind,
    sun: Daylight,
    wind_kmh: f64,
}

/// Beaufort 6, "strong breeze".
const STRONG_WIND_KMH: f64 = 39.0;

impl Default for SceneInput {
    /// The scene before any weather is known: a mild day.
    fn default() -> Self {
        Self {
            feels_celsius: 24.0,
            code: Some(1),
            kind: WeatherIconKind::PartlyCloudy,
            sun: Daylight::NOON,
            wind_kmh: 0.0,
        }
    }
}

impl SceneInput {
    /// The sun goes on moving between two updates of the weather.
    fn from_weather(weather: &WeatherSnapshot, now: chrono::DateTime<chrono::Utc>) -> Self {
        let feels = weather
            .apparent_temperature
            .filter(|value| value.is_finite())
            .unwrap_or(weather.current_temperature);
        Self {
            feels_celsius: in_celsius(weather, feels),
            code: weather.weather_code,
            kind: weather_icon_kind(weather.weather_code, &weather.condition),
            sun: daylight::city_daylight(weather, now),
            wind_kmh: weather.wind_speed.unwrap_or(0.0),
        }
    }
}

/// A temperature of this weather in Celsius, whatever unit is shown.
fn in_celsius(weather: &WeatherSnapshot, value: f64) -> f64 {
    let celsius = if weather.temperature_unit.eq_ignore_ascii_case("fahrenheit") {
        (value - 32.0) / 1.8
    } else {
        value
    };
    // 53.6 °F must be 12 °C, not 12.000000000000002.
    (celsius * 100.0).round() / 100.0
}

fn sky_for(input: &SceneInput) -> Sky {
    let sky = match (input.code, input.kind) {
        (Some(95 | 96 | 99), _) => Sky::Storm,
        // Slight rain and slight showers count as drizzle.
        (Some(61 | 80), _) => Sky::Drizzle,
        (_, WeatherIconKind::Thunderstorm) => Sky::Storm,
        (_, WeatherIconKind::Rain) => Sky::Rain,
        (_, WeatherIconKind::Drizzle) => Sky::Drizzle,
        (_, WeatherIconKind::Snow) => Sky::Snow,
        (_, WeatherIconKind::Fog) => Sky::Fog,
        (_, WeatherIconKind::Cloudy) => Sky::Cloudy,
        (_, WeatherIconKind::Clear | WeatherIconKind::PartlyCloudy) => Sky::Clear,
    };
    if matches!(sky, Sky::Cloudy | Sky::Clear) && input.wind_kmh >= STRONG_WIND_KMH {
        Sky::Wind
    } else {
        sky
    }
}

fn select_scene(input: &SceneInput) -> Scene {
    let sky = sky_for(input);
    let feels = input.feels_celsius;
    let climate = if sky == Sky::Snow || feels <= 12.0 {
        Climate::Cold
    } else if feels <= 28.0 {
        Climate::Mild
    } else {
        Climate::Hot
    };
    Scene {
        climate,
        sky,
        sun: input.sun,
    }
}

// ---------------------------------------------------------------------------
// Tools and layout
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    /// Clock.
    Hourly,
    /// Calendar.
    TenDays,
    /// Map.
    Cities,
    /// Compass.
    WindUv,
    /// Backpack and wrench.
    Settings,
}

impl Tool {
    const ALL: [Self; 5] = [
        Self::Hourly,
        Self::TenDays,
        Self::Cities,
        Self::WindUv,
        Self::Settings,
    ];

    fn label(self, language: &str) -> &'static str {
        match self {
            Self::Hourly => tr(language, "Theo giờ", "Hourly"),
            Self::TenDays => tr(language, "Theo ngày", "Daily"),
            Self::Cities => tr(language, "Thành phố", "Cities"),
            Self::WindUv => tr(language, "Gió & UV", "Wind & UV"),
            Self::Settings => tr(language, "Cài đặt", "Settings"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BoardState {
    /// The tool whose panel is open.
    pub(crate) panel: Option<Tool>,
}

impl BoardState {
    pub(crate) fn toggle(&mut self, tool: Tool) {
        self.panel = (self.panel != Some(tool)).then_some(tool);
    }
}

pub(crate) struct BoardView {
    pub(crate) state: BoardState,
    /// False while the board cannot be seen, or when Windows asks for less
    /// motion: the landscape then stands still and requests no frames.
    pub(crate) animate: bool,
    /// The footer tells of a problem. Otherwise it is not shown.
    pub(crate) notice: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BoardActions {
    pub(crate) tool: Option<Tool>,
    pub(crate) close_panel: bool,
    /// Index into the saved cities.
    pub(crate) city: Option<usize>,
}

/// What is typed and chosen in the Settings and Cities panels. City changes
/// apply and are saved at once; the other settings wait for Save.
pub(crate) struct BoardEditors {
    pub(crate) settings: SettingsEditor,
    pub(crate) cities: SettingsEditor,
    actions: Sender<SettingsAction>,
}

impl BoardEditors {
    pub(crate) fn new(actions: Sender<SettingsAction>) -> Self {
        Self {
            settings: SettingsEditor::default(),
            cities: SettingsEditor::default(),
            actions,
        }
    }

    /// Follow the open panel: each opening starts with the saved settings.
    pub(crate) fn sync(
        &mut self,
        panel: Option<Tool>,
        settings: &Settings,
        starts_with_windows: impl FnOnce() -> bool,
    ) {
        let open = panel == Some(Tool::Settings);
        if open && !self.settings.open {
            self.settings
                .load(SettingsDraft::of(settings, starts_with_windows()));
            // The form starts at its top, not at the shown city.
            self.settings.reveal_city = None;
        }
        self.settings.open = open;

        let open = panel == Some(Tool::Cities);
        if open && !self.cities.open {
            self.cities.load(SettingsDraft::of(settings, false));
        } else if !open && self.cities.open {
            // A running location request still adds its city.
            self.cities.stop_search();
        }
        self.cities.open = open;
        if self.cities.draft.language != settings.language {
            self.cities.draft.language = settings.language.clone();
        }
    }
}

/// About 20 frames per second: enough for clouds and rain, light on the
/// processor.
const FRAME_PAUSE: Duration = Duration::from_millis(60);

/// How much larger than on the usual board everything is.
fn board_unit(window: Rect) -> f32 {
    (window.width() / WINDOW_WIDTH).min(window.height() / WINDOW_HEIGHT)
}

/// Height of a line of the landscape. `share` goes from 0, the top of a usual
/// window, to 1 at the bottom. A tall window gets more sky, not more grass.
fn land_level(window: Rect, share: f32) -> f32 {
    let land = window.height().min(window.width() * 0.95);
    window.bottom() - land * (1.0 - share)
}

/// Where everything of the landscape goes.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stage {
    window: Rect,
    /// Rounding of the window itself.
    radius: f32,
    /// See `board_unit`.
    unit: f32,
}

impl Stage {
    /// The window in board units.
    fn size(&self) -> Vec2 {
        self.window.size() / self.unit
    }

    /// `land_level` in board units, from the top of the window.
    fn level(&self, share: f32) -> f32 {
        (land_level(self.window, share) - self.window.top()) / self.unit
    }
}

/// Behind text and buttons that lie on the picture. It follows the theme like
/// the text does, and is dense enough for any scene.
fn scrim(light: bool) -> Color32 {
    if light {
        Color32::from_rgba_unmultiplied(255, 255, 255, 218)
    } else {
        Color32::from_rgba_unmultiplied(12, 16, 24, 185)
    }
}

/// Buttons on the picture: the usual ones are nearly transparent when dark.
fn apply_overlay_buttons(ui: &mut egui::Ui) {
    let light = ui_light_theme();
    let [hovered, active] = if light {
        [(228, 236, 246, 245), (206, 219, 235, 250)]
    } else {
        [(54, 62, 78, 225), (84, 94, 114, 240)]
    }
    .map(|(r, g, b, a)| Color32::from_rgba_unmultiplied(r, g, b, a));
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, scrim(light)),
        (&mut widgets.hovered, hovered),
        (&mut widgets.active, active),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
    }
}

/// Chance of rain in the current hour.
fn rain_chance(weather: &WeatherSnapshot, now: chrono::DateTime<chrono::Utc>) -> Option<u8> {
    hours_from_now(&weather.hourly, weather.updated_at, now)
        .first()
        .and_then(|hour| hour.precipitation_probability)
}

// ---------------------------------------------------------------------------
// What is in the panels of the tools
// ---------------------------------------------------------------------------

/// Everything below the heading, and the button to close the panel, which is in
/// that heading at `close`.
#[allow(clippy::too_many_arguments)]
fn panel_content(
    ui: &mut egui::Ui,
    area: Rect,
    tool: Tool,
    panel: &WeatherPanel<'_>,
    editors: &mut BoardEditors,
    glass: f32,
    close: Pos2,
    asked: &mut BoardActions,
) {
    /// Five days fit beside each other.
    const NARROW_DAY_WIDTH: f32 = 62.0;
    let language = &panel.settings.language;
    match (tool, panel.snapshot) {
        (Tool::Hourly, Some(weather)) => {
            let dress = StripDress {
                gradient: true,
                framed: true,
            };
            hourly_strip(ui, area, "board-hourly", panel, weather, glass, dress);
        }
        (Tool::TenDays, Some(weather)) => {
            let days = (NARROW_DAY_WIDTH, true);
            daily_strip(ui, area, "board-daily", panel, weather, glass, days);
        }
        (Tool::Cities, _) => cities_panel(ui, area, panel, editors, asked),
        (Tool::Settings, _) => settings_side_panel(ui, area, editors),
        (Tool::WindUv, Some(weather)) => paint_wind_panel(ui.painter(), area, panel, weather),
        _ => {
            let text = single_line(
                ui.painter(),
                tray_status(panel.settings, panel.failed),
                14.0,
                flyout_palette::SECONDARY(),
                area.width() - 28.0,
            );
            paint_centered(ui.painter(), area.center(), text);
        }
    }
    asked.close_panel = sized_round_button(
        ui,
        close,
        28.0,
        RoundIcon::Close,
        true,
        tr(language, "Đóng bảng này (Esc)", "Close this panel (Esc)"),
    )
    .clicked();
}

/// Buttons that fit the narrow panel.
fn apply_panel_style(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.spacing_mut().button_padding = vec2(6.0, GLASS_BUTTON_PADDING[1]);
    if let Some(font) = ui.style_mut().text_styles.get_mut(&egui::TextStyle::Button) {
        font.size = 13.0;
    }
}

/// Progress, the last message or else `hint`, on one line.
fn paint_status(ui: &egui::Ui, row: Rect, editor: &SettingsEditor, hint: &str) {
    let (text, color, busy) = if let Some(progress) = editor.progress() {
        (progress, flyout_palette::SECONDARY(), true)
    } else if editor.status.is_empty() {
        (hint, flyout_palette::MUTED(), false)
    } else if editor.status_is_error {
        (editor.status.as_str(), ui.visuals().error_fg_color, false)
    } else {
        (editor.status.as_str(), flyout_palette::SECONDARY(), false)
    };
    let icon = if busy { 22.0 } else { 0.0 };
    let line = single_line(ui.painter(), text, 12.5, color, row.width() - icon);
    let shortened = line.elided;
    let left = row.center().x - (line.size().x + icon) / 2.0;
    if busy {
        settings_spinner(ui, pos2(left + 8.0, row.center().y));
    }
    let min = pos2(left + icon, row.center().y - line.size().y / 2.0);
    ui.painter().galley(min, line, color);
    if shortened {
        ui.interact(row, ui.id().with("board-status"), egui::Sense::hover())
            .on_hover_text(text);
    }
}

/// The settings that have nothing to do with a place. The drawer of the
/// classic board has them as well.
fn settings_side_panel(ui: &mut egui::Ui, card: Rect, editors: &mut BoardEditors) {
    const GAP: f32 = 12.0;
    let editor = &mut editors.settings;
    let lang = editor.draft.language.clone();
    let area = Rect::from_min_max(card.min + vec2(14.0, 9.0), card.max - vec2(14.0, 10.0));
    if !area.is_positive() {
        return;
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        apply_panel_style(ui);
        // Only a very low window needs to scroll.
        egui::ScrollArea::vertical()
            .id_salt("board-settings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                settings_options(ui, &mut editor.draft, GAP);
                let row = settings_row(ui, SETTINGS_CHECK_HEIGHT);
                startup_checkbox(ui, row, editor);
                ui.add_space(GAP);
                let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
                let button = Rect::from_center_size(row.center(), vec2(200.0, row.height()));
                save_button(ui, button, editor, &editors.actions);
                ui.add_space(8.0);
                let row = settings_row(ui, SETTINGS_CAPTION_HEIGHT);
                let hint = if editor.draft.board_style == "classic" {
                    tr(
                        &lang,
                        "Bấm Lưu để đổi sang bảng Cổ điển.",
                        "Click Save to switch to the Classic board.",
                    )
                } else {
                    tr(
                        &lang,
                        "Thay đổi chỉ được giữ khi bấm Lưu.",
                        "Changes are kept only after Save.",
                    )
                };
                paint_status(ui, row, editor, hint);
            });
    });
}

/// Heights of two lists in `room`: the first gets what it wants as long as the
/// second keeps what it wants or half of the room.
fn share_height(room: f32, [first, second]: [f32; 2]) -> [f32; 2] {
    let room = room.max(0.0);
    let first = first.min((room - second).max(room / 2.0));
    [first, room - first]
}

const LIST_ROW_GAP: f32 = 3.0;

fn list_height(rows: usize) -> f32 {
    (rows as f32 * (GLASS_BUTTON_HEIGHT + LIST_ROW_GAP) - LIST_ROW_GAP).max(0.0)
}

/// Scrolling rows in `area`. `row` draws one.
fn row_list(
    ui: &mut egui::Ui,
    area: Rect,
    id: &str,
    count: usize,
    mut row: impl FnMut(&mut egui::Ui, Rect, usize),
) {
    if area.height() < 8.0 {
        return;
    }
    // Room for the floating scroll bar.
    let scroll_bar = if list_height(count) > area.height() + 0.5 {
        12.0
    } else {
        0.0
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.visuals_mut().clip_rect_margin = 0.0;
        ui.spacing_mut().item_spacing = vec2(0.0, LIST_ROW_GAP);
        egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for index in 0..count {
                    let place = settings_row(ui, GLASS_BUTTON_HEIGHT);
                    row(ui, place.with_max_x(place.right() - scroll_bar), index);
                }
            });
    });
}

/// Everything about places: search, current location and the saved cities.
fn cities_panel(
    ui: &mut egui::Ui,
    card: Rect,
    panel: &WeatherPanel<'_>,
    editors: &mut BoardEditors,
    asked: &mut BoardActions,
) {
    let language = &panel.settings.language;
    let editor = &mut editors.cities;
    let actions = &editors.actions;
    apply_panel_style(ui);
    let (left, right) = (card.left() + 14.0, card.right() - 14.0);
    let row = |top: f32, height: f32| {
        Rect::from_min_max(
            pos2(left, card.top() + top),
            pos2(right, card.top() + top + height),
        )
    };
    let hint = tr(language, "Tìm để thêm thành phố", "Search to add a city");
    let search = row(9.0, GLASS_BUTTON_HEIGHT);
    city_search_row(ui, search, editor, EditorPlace::Cities, actions, hint);
    let location = row(47.0, GLASS_BUTTON_HEIGHT);
    location_button(ui, location, editor, EditorPlace::Cities, actions);
    let hint = tr(
        language,
        "Thay đổi ở đây được lưu ngay.",
        "Changes here are saved right away.",
    );
    paint_status(ui, row(82.0, SETTINGS_CAPTION_HEIGHT), editor, hint);

    const CAPTION: f32 = 21.0;
    let caption = |ui: &egui::Ui, top: f32, text: &str| {
        let color = flyout_palette::MUTED();
        let text = single_line(ui.painter(), text, 12.5, color, right - left);
        ui.painter().galley(pos2(left, top), text, color);
    };
    let mut top = card.top() + 107.0;
    let bottom = card.bottom() - 12.0;
    let cities = &panel.settings.cities;
    if !editor.results.is_empty() {
        let room = bottom - top - CAPTION * 2.0 - 8.0;
        let wanted = [editor.results.len(), cities.len().max(1)].map(list_height);
        let [height, _] = share_height(room, wanted);
        caption(
            ui,
            top,
            tr(
                language,
                "Kết quả tìm kiếm: bấm để thêm",
                "Search results: click to add",
            ),
        );
        let area = Rect::from_min_max(
            pos2(left, top + CAPTION),
            pos2(right, top + CAPTION + height),
        );
        let results = &editor.results;
        row_list(
            ui,
            area,
            "board-results",
            results.len(),
            |ui, row, index| {
                if result_row(ui, row, index, &results[index].display_name()) {
                    let city = SavedCity::from_search(&results[index]);
                    let _ = actions.send(SettingsAction::AddCity(city));
                    ui.ctx().request_repaint();
                }
            },
        );
        top = area.bottom() + 8.0;
    }

    caption(ui, top, tr(language, "Đã lưu", "Saved"));
    let area = Rect::from_min_max(pos2(left, top + CAPTION), pos2(right, bottom));
    if cities.is_empty() {
        let text = single_line(
            ui.painter(),
            tr(language, "Chưa có thành phố nào.", "No cities yet."),
            14.0,
            flyout_palette::SECONDARY(),
            area.width(),
        );
        paint_centered(ui.painter(), area.center(), text);
        return;
    }
    let labels = city_labels(cities, language);
    let active = panel.settings.city_list().active;
    let removable = cities.len() > 1;
    let reveal = editor.reveal_city.take();
    row_list(ui, area, "board-cities", cities.len(), |ui, row, index| {
        if reveal == Some(index) {
            ui.scroll_to_rect(row, None);
        }
        let label = &labels[index];
        let active = index == active;
        let (chosen, removed) =
            saved_city_row(ui, row, index, label, active, removable, true, language);
        if chosen {
            asked.city = Some(index);
            editor.status.clear();
        }
        if removed {
            let _ = actions.send(SettingsAction::RemoveCity(cities[index].clone()));
            ui.ctx().request_repaint();
        }
    });
}

/// A found place with a plus sign. True when it was clicked.
fn result_row(ui: &egui::Ui, row: Rect, index: usize, label: &str) -> bool {
    let response = ui
        .interact(row, ui.id().with(("result", index)), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.is_pointer_button_down_on() {
        flyout_palette::CONTROL_ACTIVE()
    } else if response.hovered() || response.has_focus() {
        flyout_palette::CONTROL_HOVER()
    } else {
        flyout_palette::ROW_FILL()
    };
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let painter = ui.painter();
    painter.rect_filled(row, egui::CornerRadius::same(8), fill);
    let center = pos2(row.left() + 16.0, row.center().y);
    for arm in [vec2(4.5, 0.0), vec2(0.0, 4.5)] {
        painter.line_segment(
            [center - arm, center + arm],
            egui::Stroke::new(1.6_f32, flyout_palette::PRIMARY()),
        );
    }
    city_row_text(ui, row, label, false, response).clicked()
}

/// Name of the direction the wind comes from.
fn wind_direction_name(degrees: f64, language: &str) -> &'static str {
    const VI: [&str; 8] = [
        "Bắc",
        "Đông Bắc",
        "Đông",
        "Đông Nam",
        "Nam",
        "Tây Nam",
        "Tây",
        "Tây Bắc",
    ];
    const EN: [&str; 8] = [
        "north",
        "northeast",
        "east",
        "southeast",
        "south",
        "southwest",
        "west",
        "northwest",
    ];
    let index = (degrees.rem_euclid(360.0) / 45.0).round() as usize % 8;
    tr(language, VI[index], EN[index])
}

fn paint_wind_panel(
    painter: &egui::Painter,
    card: Rect,
    panel: &WeatherPanel<'_>,
    weather: &WeatherSnapshot,
) {
    let language = &panel.settings.language;
    // The cells below need 150 points.
    let radius = ((card.height() - 223.0) / 2.0).clamp(20.0, 66.0);
    let center = pos2(card.center().x, card.top() + 19.0 + radius);
    let direction = weather.wind_direction.filter(|value| value.is_finite());
    let muted = flyout_palette::MUTED();
    painter.circle_filled(center, radius, flyout_palette::METRIC_FILL());
    painter.circle_stroke(center, radius, egui::Stroke::new(1.5_f32, muted));
    let toward = |degrees: f32| Vec2::angled((degrees - 90.0).to_radians());
    for step in 0..16 {
        let out = toward(step as f32 * 22.5);
        let length = if step % 2 == 0 { 7.0 } else { 4.0 };
        painter.line_segment(
            [center + out * (radius - length), center + out * radius],
            egui::Stroke::new(1.2_f32, muted),
        );
    }
    let names = tr(language, "B Đ N T", "N E S W").split(' ');
    for (step, name) in names.enumerate() {
        strip_text(
            painter,
            center.x + toward(step as f32 * 90.0).x * (radius - 15.0),
            center.y + toward(step as f32 * 90.0).y * (radius - 15.0),
            name,
            12.5,
            flyout_palette::PRIMARY(),
        );
    }
    if let Some(degrees) = direction {
        // From where the wind comes to where it blows.
        let from = toward(degrees as f32);
        let side = from.rot90();
        let reach = radius - 24.0;
        let color = accent_border(true).to_opaque();
        let tip = center - from * reach;
        painter.line_segment(
            [center + from * reach, tip + from * 8.0],
            egui::Stroke::new(3.0_f32, color),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![
                tip,
                tip + from * 13.0 + side * 7.0,
                tip + from * 13.0 - side * 7.0,
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
    let wind = match direction {
        Some(degrees) => format!(
            "{} • {} {}",
            format_optional_wind(weather.wind_speed),
            tr(language, "từ hướng", "from the"),
            wind_direction_name(degrees, language)
        ),
        // Weather saved by an older version.
        None => format!(
            "{} • {}",
            format_optional_wind(weather.wind_speed),
            tr(language, "chưa có hướng gió", "direction not loaded")
        ),
    };
    let text = single_line(
        painter,
        &wind,
        15.0,
        flyout_palette::PRIMARY(),
        card.width() - 24.0,
    );
    paint_centered(painter, pos2(center.x, center.y + radius + 20.0), text);

    let grid = Rect::from_min_max(
        pos2(card.left() + 12.0, center.y + radius + 40.0),
        card.max - Vec2::splat(12.0),
    );
    let cell = vec2(
        (grid.width() - 8.0) / 2.0,
        ((grid.height() - 8.0) / 2.0).max(1.0),
    );
    let cells = [
        (
            uv_label(weather.uv_index, language),
            tr(language, "Chỉ số UV", "UV index"),
        ),
        (
            format_optional_percent(weather.humidity),
            tr(language, "Độ ẩm", "Humidity"),
        ),
        (
            format_optional_temperature(weather.apparent_temperature, panel.settings.unit_symbol()),
            tr(language, "Cảm giác như", "Feels like"),
        ),
        (
            format_optional_percent(rain_chance(weather, panel.now)),
            tr(language, "Khả năng mưa", "Chance of rain"),
        ),
    ];
    for (index, (value, label)) in cells.into_iter().enumerate() {
        let min = grid.min
            + vec2(
                (index % 2) as f32 * (cell.x + 8.0),
                (index / 2) as f32 * (cell.y + 8.0),
            );
        let rect = Rect::from_min_size(min, cell);
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(12),
            flyout_palette::METRIC_FILL(),
        );
        for (offset, size, color, text) in [
            (-9.0, 17.0, flyout_palette::PRIMARY(), value.as_str()),
            (13.0, 12.5, muted, label),
        ] {
            let line = single_line(painter, text, size, color, cell.x - 10.0);
            paint_centered(painter, rect.center() + vec2(0.0, offset), line);
        }
    }
}

#[cfg(test)]
mod tests;
