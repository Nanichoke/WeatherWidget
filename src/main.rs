#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod board;
mod motion;
mod update;
mod weather;

use anyhow::{Context, Result};
use board::Tool;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use update::{UpdateAction, UpdateError, Updater};
use weather::WeatherSnapshot;

const WINDOW_TITLE: &str = "WeatherWidget";
const WINDOW_WIDTH: f32 = 840.0;
const WINDOW_HEIGHT: f32 = 480.0;
/// The board cannot be made smaller by hand: the circle with an open panel and
/// all texts still fit.
const WINDOW_MIN_SIZE: (f64, f64) = (700.0, 420.0);
const SETTINGS_CITY_GAP: f32 = 4.0;
const SETTINGS_CHECK_HEIGHT: f32 = 22.0;
// Transparent rim around the glass card inside the menu window.
const CONTEXT_MENU_INSET: f32 = 8.0;
// Between two rows, and between a caption and its row.
const SETTINGS_ROW_GAP: f32 = 14.0;
const SETTINGS_CAPTION_GAP: f32 = 6.0;
const SETTINGS_CAPTION_HEIGHT: f32 = 18.0;
const SETTINGS_COLUMN_GAP: f32 = 8.0;
// Visible gap between the main window and the menu beside it,
// and the least distance to the edge of the work area.
const BESIDE_GAP: f64 = 12.0;
// Visible gap between the hover popup and the menu beside it.
const POPUP_MENU_GAP: f64 = 10.0;
const WORK_AREA_MARGIN: f64 = 8.0;
// Button shape shared by the context menu and Settings.
const GLASS_BUTTON_HEIGHT: f32 = 30.0;
const GLASS_BUTTON_RADIUS: u8 = 10;
const GLASS_BUTTON_PADDING: [f32; 2] = [12.0, 7.0];
const CONTEXT_MENU_TITLE: &str = "WeatherWidget context menu";
const CITY_MENU_TITLE: &str = "WeatherWidget cities";
const CITY_MENU_WIDTH: f32 = 320.0;
const CITY_MENU_RADIUS: f32 = 16.0;
const CITY_MENU_PADDING: f32 = 8.0;
const CITY_MENU_ROW_HEIGHT: f32 = 34.0;
const CITY_MENU_ROW_GAP: f32 = 2.0;
/// Longer lists scroll. The last visible row is cut in half, so that it shows.
const CITY_MENU_MAX_HEIGHT: f32 =
    CITY_MENU_PADDING * 2.0 + CITY_MENU_ROW_HEIGHT * 8.5 + CITY_MENU_ROW_GAP * 8.0;
const CONTEXT_MENU_WIDTH: f32 = 224.0;
const CONTEXT_MENU_HEIGHT: f32 = 208.0;
const ABOUT_TITLE: &str = "WeatherWidget About";
const ABOUT_WIDTH: f32 = 420.0;
const ABOUT_HEIGHT: f32 = 470.0;
const ABOUT_INSET: f32 = 8.0;
const HOST_HIDDEN_POSITION: [f32; 2] = [-10_000.0, -10_000.0];
const HOST_HIDDEN_SIZE: [f32; 2] = [1.0, 1.0];
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn city_menu_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(CITY_MENU_TITLE)
}

fn context_menu_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(CONTEXT_MENU_TITLE)
}

fn about_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(ABOUT_TITLE)
}

fn is_vi(language: &str) -> bool {
    language.eq_ignore_ascii_case("vi")
}

/// Pick the string for the chosen UI language ("vi" or "en").
fn tr<'a>(language: &str, vi: &'a str, en: &'a str) -> &'a str {
    if is_vi(language) {
        vi
    } else {
        en
    }
}

/// Condition text in the chosen language, from the WMO weather code when
/// present; older cache files only have the English condition text, which
/// is translated by name as a fallback.
/// Place names are stored as data, so translate the well-known ones for
/// display and strip Vietnamese diacritics for English otherwise.
fn display_place_name(name: &str, language: &str) -> String {
    let trimmed = name.trim();
    if is_vi(language) {
        return match trimmed {
            "Hanoi" | "Hanoi City" => "Thành phố Hà Nội".into(),
            "Ho Chi Minh City" => "Thành phố Hồ Chí Minh".into(),
            "Vietnam" => "Việt Nam".into(),
            UNNAMED_LOCATION => "Vị trí hiện tại".into(),
            _ => trimmed.to_string(),
        };
    }
    match trimmed {
        "Thành phố Hà Nội" | "Hà Nội" => return "Hanoi".into(),
        "Thành phố Hồ Chí Minh" | "Hồ Chí Minh" => return "Ho Chi Minh City".into(),
        "Việt Nam" => return "Vietnam".into(),
        _ => {}
    }
    trimmed
        .chars()
        .map(|ch| match ch {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ầ' | 'Ấ'
            | 'Ẩ' | 'Ẫ' | 'Ậ' => 'A',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => {
                'e'
            }
            'È' | 'É' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => {
                'E'
            }
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'I',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' => 'o',
            'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ờ' | 'Ớ'
            | 'Ở' | 'Ỡ' | 'Ợ' => 'O',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => {
                'u'
            }
            'Ù' | 'Ú' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => {
                'U'
            }
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'Y',
            'đ' => 'd',
            'Đ' => 'D',
            other => other,
        })
        .collect()
}

/// Stored name of a detected position whose city could not be found out.
const UNNAMED_LOCATION: &str = "Current location";

/// Spelling of a place name for comparisons: "Thành phố Hà Nội", "Hà Nội" and
/// "Hanoi" are the same.
fn place_key(name: &str) -> String {
    let name = display_place_name(name, "en").to_lowercase();
    let name = weather::strip_place_prefix(name.trim());
    match name.strip_suffix(" city").unwrap_or(name) {
        "ha noi" => "hanoi".into(),
        other => other.trim().into(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct SavedCity {
    /// As found or typed; translated only for display.
    #[serde(default)]
    city: String,
    #[serde(default)]
    country: String,
    /// Only shown to tell places with the same name apart.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    region: String,
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default = "default_timezone")]
    timezone: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place_id: Option<u64>,
    /// Looked up in the background; until then `city` and `country` are
    /// shown. Last, because TOML tables must follow the plain values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    names: Option<weather::LocalNames>,
}

impl SavedCity {
    /// The same entry, whatever has been looked up for it since.
    fn is_entry(&self, other: &Self) -> bool {
        self.city == other.city && self.coordinates() == other.coordinates()
    }

    /// City, country and region in the chosen language.
    fn names_in(&self, language: &str) -> weather::PlaceNames {
        let found = self.names.as_ref().map(|names| {
            if is_vi(language) {
                &names.vi
            } else {
                &names.en
            }
        });
        let pick = |found: Option<&String>, stored: &str| {
            let name = found.filter(|name| !name.trim().is_empty());
            display_place_name(name.map_or(stored, |name| name), language)
        };
        weather::PlaceNames {
            city: pick(found.map(|names| &names.city), &self.city),
            country: pick(found.map(|names| &names.country), &self.country),
            region: pick(found.map(|names| &names.region), &self.region),
        }
    }

    fn set_names(&mut self, mut names: weather::LocalNames) {
        // Keep the stored Vietnamese spelling, e.g. with "Thành phố".
        if !self.city.is_ascii() && place_key(&self.city) == place_key(&names.vi.city) {
            names.vi.city = self.city.clone();
        }
        self.names = Some(names);
    }

    fn from_search(place: &weather::CityResult) -> Self {
        Self {
            city: place.name.trim().into(),
            country: place.country.clone().unwrap_or_default(),
            region: place.region.clone().unwrap_or_default(),
            latitude: Some(place.latitude),
            longitude: Some(place.longitude),
            timezone: default_timezone(),
            place_id: place.id,
            names: None,
        }
    }

    fn from_location(location: &weather::DetectedLocation) -> Self {
        Self {
            city: location.city.trim().into(),
            country: location.country.trim().into(),
            region: String::new(),
            latitude: Some(location.latitude),
            longitude: Some(location.longitude),
            timezone: default_timezone(),
            place_id: None,
            names: None,
        }
    }

    /// Tidy an entry of the settings file; false when it names no place.
    fn normalize(&mut self) -> bool {
        for text in [&mut self.city, &mut self.country, &mut self.region] {
            *text = text.trim().to_string();
        }
        self.timezone = self.timezone.trim().to_string();
        if self.timezone.is_empty() {
            self.timezone = default_timezone();
        }
        if !self
            .coordinates()
            .is_some_and(|(lat, lon)| weather::validate_coordinates(lat, lon).is_ok())
        {
            self.latitude = None;
            self.longitude = None;
        } else if self.city.is_empty() {
            self.city = UNNAMED_LOCATION.into();
        }
        !self.city.is_empty()
    }

    fn coordinates(&self) -> Option<(f64, f64)> {
        self.latitude.zip(self.longitude)
    }

    /// The same place, also when it was found once by name and once by
    /// position, or in the other language.
    fn same_place(&self, other: &Self) -> bool {
        let name = place_key(&self.city);
        let same_name = name == place_key(&other.city);
        match (self.coordinates(), other.coordinates()) {
            (Some(a), Some(b)) => {
                let degrees = (a.0 - b.0).abs().max((a.1 - b.1).abs());
                // Half a degree is about 50 km: one city, not a namesake.
                degrees < 0.01
                    || (same_name && name != place_key(UNNAMED_LOCATION) && degrees < 0.5)
            }
            _ => {
                let (a, b) = (place_key(&self.country), place_key(&other.country));
                same_name && (a.is_empty() || b.is_empty() || a == b)
            }
        }
    }
}

/// Pause before looking up place names again after a network error.
const NAMES_RETRY: Duration = Duration::from_secs(120);

/// The saved cities without duplicates, and which one is shown.
#[derive(Debug, Clone, Default, PartialEq)]
struct CityList {
    cities: Vec<SavedCity>,
    active: usize,
}

impl CityList {
    /// Append a city. `Err` is the index of the same place already there.
    fn add(&mut self, city: SavedCity) -> std::result::Result<usize, usize> {
        if let Some(index) = self.cities.iter().position(|saved| saved.same_place(&city)) {
            return Err(index);
        }
        self.cities.push(city);
        Ok(self.cities.len() - 1)
    }

    /// Remove a city, but never the last one. Without the active city, the
    /// first remaining one becomes active.
    fn remove(&mut self, index: usize) -> bool {
        if self.cities.len() < 2 || index >= self.cities.len() {
            return false;
        }
        self.cities.remove(index);
        if index == self.active {
            self.active = 0;
        } else if index < self.active {
            self.active -= 1;
        }
        true
    }

    fn select(&mut self, city: &SavedCity) -> bool {
        let index = self.cities.iter().position(|saved| saved.is_entry(city));
        self.active = index.unwrap_or(self.active);
        index.is_some()
    }
}

/// "City, Country" of every entry, with the region where that is ambiguous.
fn city_labels(cities: &[SavedCity], language: &str) -> Vec<String> {
    let names: Vec<_> = cities.iter().map(|city| city.names_in(language)).collect();
    let short: Vec<String> = names
        .iter()
        .map(|names| city_country_label(&names.city, &names.country, language))
        .collect();
    names
        .iter()
        .zip(&short)
        .map(|(names, label)| {
            let ambiguous = short.iter().filter(|other| *other == label).count() > 1;
            if ambiguous && !names.region.is_empty() {
                let name = format!("{}, {}", names.city, names.region);
                city_country_label(&name, &names.country, language)
            } else {
                label.clone()
            }
        })
        .collect()
}

fn city_country_label(city: &str, country: &str, language: &str) -> String {
    let city = display_place_name(city, language);
    let country = display_place_name(country, language);
    if country.trim().is_empty() || city.eq_ignore_ascii_case(&country) {
        city
    } else {
        format!("{city}, {country}")
    }
}

fn condition_label(code: Option<u8>, condition: &str, language: &str) -> String {
    let (vi, en) = match code {
        Some(0) => ("Trời quang", "Clear"),
        Some(1) => ("Trời quang nhẹ", "Mainly clear"),
        Some(2) => ("Có mây rải rác", "Partly cloudy"),
        Some(3) => ("Nhiều mây", "Cloudy"),
        Some(45 | 48) => ("Sương mù", "Fog"),
        Some(51 | 53 | 55) => ("Mưa phùn", "Drizzle"),
        Some(56 | 57) => ("Mưa phùn đóng băng", "Freezing drizzle"),
        Some(61 | 63 | 65) => ("Mưa", "Rain"),
        Some(66 | 67) => ("Mưa đóng băng", "Freezing rain"),
        Some(71 | 73 | 75 | 77) => ("Tuyết", "Snow"),
        Some(80..=82) => ("Mưa rào", "Rain showers"),
        Some(85 | 86) => ("Mưa tuyết", "Snow showers"),
        Some(95) => ("Dông", "Thunderstorm"),
        Some(96 | 99) => ("Dông kèm mưa đá", "Thunderstorm with hail"),
        Some(_) => ("Không rõ", "Unknown"),
        None => match condition {
            "Clear" => ("Trời quang", "Clear"),
            "Mainly clear" => ("Trời quang nhẹ", "Mainly clear"),
            "Partly cloudy" => ("Có mây rải rác", "Partly cloudy"),
            "Cloudy" => ("Nhiều mây", "Cloudy"),
            "Fog" => ("Sương mù", "Fog"),
            "Drizzle" => ("Mưa phùn", "Drizzle"),
            "Freezing drizzle" => ("Mưa phùn đóng băng", "Freezing drizzle"),
            "Rain" => ("Mưa", "Rain"),
            "Freezing rain" => ("Mưa đóng băng", "Freezing rain"),
            "Snow" => ("Tuyết", "Snow"),
            "Rain showers" => ("Mưa rào", "Rain showers"),
            "Snow showers" => ("Mưa tuyết", "Snow showers"),
            "Thunderstorm" => ("Dông", "Thunderstorm"),
            "Thunderstorm with hail" => ("Dông kèm mưa đá", "Thunderstorm with hail"),
            other => return other.to_string(),
        },
    };
    tr(language, vi, en).to_string()
}

fn weekday_label(date: chrono::NaiveDate, language: &str) -> String {
    use chrono::Datelike;
    if is_vi(language) {
        match date.weekday() {
            chrono::Weekday::Mon => "T2",
            chrono::Weekday::Tue => "T3",
            chrono::Weekday::Wed => "T4",
            chrono::Weekday::Thu => "T5",
            chrono::Weekday::Fri => "T6",
            chrono::Weekday::Sat => "T7",
            chrono::Weekday::Sun => "CN",
        }
        .to_string()
    } else {
        date.format("%a").to_string()
    }
}

/// Heading of a day column. With ten days the same weekday comes twice, so
/// the date goes with it.
fn day_label(date: chrono::NaiveDate, language: &str) -> String {
    let format = if is_vi(language) {
        "%-d/%-m"
    } else {
        "%-m/%-d"
    };
    format!("{} {}", weekday_label(date, language), date.format(format))
}

/// The menu item doubles as the badge of a version that is waiting.
fn update_menu_label(updater: &Updater, language: &str) -> String {
    match updater.waiting() {
        Some((version, _)) => format!("{} {version}...", tr(language, "Có bản mới", "New version")),
        None => UpdateAction::Check.label(language).into(),
    }
}

/// An item of the tray icon's right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuItem {
    Refresh,
    Settings,
    CheckUpdates,
    About,
    Exit,
}

fn context_menu_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(egui::Color32::TRANSPARENT)
        .inner_margin(egui::Margin::same(16))
}

fn context_menu_style(ui: &mut egui::Ui) {
    ui.set_min_width(CONTEXT_MENU_WIDTH - 32.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.spacing_mut().button_padding = GLASS_BUTTON_PADDING.into();
}

/// The items of the menu from top to bottom; returns the one clicked. The
/// board itself opens and closes with a left click on the tray icon.
fn context_menu_items(ui: &mut egui::Ui, language: &str, update_label: &str) -> Option<MenuItem> {
    let size = egui::vec2(ui.available_width(), GLASS_BUTTON_HEIGHT);
    let mut clicked = None;
    for (item, label) in [
        (
            MenuItem::Refresh,
            tr(language, "Làm mới ngay", "Refresh now"),
        ),
        (
            MenuItem::Settings,
            tr(language, "Cài đặt...", "Settings..."),
        ),
        (MenuItem::CheckUpdates, update_label),
        (MenuItem::About, tr(language, "Giới thiệu...", "About...")),
        (MenuItem::Exit, tr(language, "Thoát", "Exit")),
    ] {
        if item == MenuItem::Exit {
            ui.separator();
        }
        if ui.add_sized(size, egui::Button::new(label)).clicked() {
            clicked = Some(item);
        }
    }
    clicked
}

/// Latest physical left-button press captured by the low-level mouse hook.
///
/// The hook callback only records the point/time and returns immediately;
/// App::update decides on the UI thread whether that press was outside the
/// context menu. The weather window and Settings never close from it: by the
/// time the press is examined, a window that closed itself on that same click
/// is already gone and the press would look like one outside. Recording the press (rather than polling the button
/// every 250 ms) means a quick desktop click cannot be missed, while the
/// timestamp prevents a click that happened before a surface opened from
/// closing that surface when the parent processes it a frame later.
static LEFT_CLICK_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static LEFT_CLICK_X: AtomicI32 = AtomicI32::new(0);
static LEFT_CLICK_Y: AtomicI32 = AtomicI32::new(0);
static LEFT_CLICK_TICK_MS: AtomicU64 = AtomicU64::new(0);
static PROCESS_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn monotonic_ms() -> u64 {
    PROCESS_START
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

/// Whether a recorded press closes the context menu (and the hover popup
/// pinned beside it).
fn outside_click_closes_menu(
    click_tick_ms: u64,
    menu_open_tick_ms: Option<u64>,
    inside_menu_area: bool,
) -> bool {
    !inside_menu_area && menu_open_tick_ms.is_some_and(|opened| opened <= click_tick_ms)
}

unsafe extern "system" fn left_click_hook(
    code: i32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, PostMessageW, MSLLHOOKSTRUCT, WM_LBUTTONDOWN, WM_LBUTTONUP,
    };

    let pressed = wparam == WM_LBUTTONDOWN as usize;
    if code >= 0 && (pressed || wparam == WM_LBUTTONUP as usize) {
        // The tray thread tells a click on the icon from a long press. The
        // shell reports a click only after the release.
        let info = &*(lparam as *const MSLLHOOKSTRUCT);
        let tray = TRAY.hwnd.load(Ordering::SeqCst);
        if tray != 0 {
            let point = info.pt.x as u16 as u32 | (info.pt.y as u16 as u32) << 16;
            PostMessageW(
                tray as _,
                TRAY_BUTTON_MESSAGE,
                usize::from(pressed),
                point as isize,
            );
        }
    }
    if code >= 0 && pressed {
        let info = &*(lparam as *const MSLLHOOKSTRUCT);
        LEFT_CLICK_X.store(info.pt.x, Ordering::SeqCst);
        LEFT_CLICK_Y.store(info.pt.y, Ordering::SeqCst);
        LEFT_CLICK_TICK_MS.store(monotonic_ms(), Ordering::SeqCst);
        LEFT_CLICK_SEQUENCE.fetch_add(1, Ordering::SeqCst);
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

/// Install a process-lifetime low-level mouse hook on its own message-loop
/// thread. It observes the left button only; it never blocks, modifies
/// or swallows input, and the callback does no allocation, logging or window
/// enumeration, so it stays well inside Windows' hook time budget.
fn spawn_left_click_hook(log_path: PathBuf) {
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, MSG, WH_MOUSE_LL,
        };

        let hook = unsafe {
            SetWindowsHookExW(WH_MOUSE_LL, Some(left_click_hook), std::ptr::null_mut(), 0)
        };
        if hook.is_null() {
            append_log(
                &log_path,
                "warning: could not install left-click hook; click-outside dismissal unavailable",
            );
            return;
        }
        append_log(
            &log_path,
            "left-click hook installed for click-outside dismissal",
        );

        let mut message: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    });
}

fn visible_window_rect_by_title(title: &'static str) -> Option<PhysicalRect> {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible},
    };

    let hwnd = find_window_by_title(title)?;
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return None;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    Some((
        rect.left as f64,
        rect.top as f64,
        rect.right as f64,
        rect.bottom as f64,
    ))
}

fn point_in_rect(point: (i32, i32), rect: PhysicalRect) -> bool {
    let x = point.0 as f64;
    let y = point.1 as f64;
    x >= rect.0 && x < rect.2 && y >= rect.1 && y < rect.3
}

type PhysicalRect = (f64, f64, f64, f64);

/// The location fields describe the shown city, as in files from before there
/// was a list; `cities` holds all saved ones, including it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Settings {
    #[serde(default = "default_city")]
    city: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default = "default_timezone")]
    timezone: String,
    #[serde(default = "default_unit")]
    temperature_unit: String,
    #[serde(default = "default_refresh")]
    refresh_minutes: u64,
    #[serde(default = "default_language")]
    language: String,
    /// "light", "dark" or "system". Old files have no value and keep the
    /// dark appearance they had before themes existed.
    #[serde(default = "default_theme")]
    theme: String,
    /// "circle" or "classic" main board, see `BoardStyle`. Old files have no
    /// value and get the circle.
    #[serde(default = "default_board_style")]
    board_style: String,
    /// Last, because TOML tables must follow the plain values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cities: Vec<SavedCity>,
}

fn default_city() -> String {
    String::new()
}

fn default_timezone() -> String {
    "auto".into()
}

fn default_unit() -> String {
    "celsius".into()
}

fn default_refresh() -> u64 {
    60
}

fn default_language() -> String {
    "vi".into()
}

fn default_theme() -> String {
    "dark".into()
}

/// The main board. Settings keep it as a word, so that a file of another
/// version always loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoardStyle {
    /// A ring of five icons in a landscape.
    Circle,
    Classic,
}

impl BoardStyle {
    const ALL: [Self; 2] = [Self::Circle, Self::Classic];
    /// Styles of older versions. Their files load, and get the circle.
    const REMOVED: [&str; 2] = ["campsite", "anime"];

    fn code(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Classic => "classic",
        }
    }

    fn parse(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|style| style.code() == code)
    }

    fn label(self, language: &str) -> &'static str {
        match self {
            Self::Circle => tr(language, "Vòng tròn", "Circle"),
            Self::Classic => tr(language, "Cổ điển", "Classic"),
        }
    }
}

fn default_board_style() -> String {
    BoardStyle::Circle.code().into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            city: default_city(),
            country: String::new(),
            latitude: None,
            longitude: None,
            timezone: default_timezone(),
            temperature_unit: default_unit(),
            refresh_minutes: default_refresh(),
            language: default_language(),
            theme: default_theme(),
            board_style: default_board_style(),
            cities: Vec::new(),
        }
    }
}

struct SettingsLoad {
    settings: Settings,
    /// The file is from before the city list and should be written again.
    migrated: bool,
    warning: Option<String>,
    modified: Option<SystemTime>,
}

impl Settings {
    fn load(path: &Path) -> SettingsLoad {
        let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();

        if !path.exists() {
            let settings = Self::default();
            let warning = write_default_settings(path)
                .err()
                .map(|error| format!("Could not create settings at {}: {error}", path.display()));
            return SettingsLoad {
                settings,
                migrated: false,
                warning,
                modified: fs::metadata(path).and_then(|meta| meta.modified()).ok(),
            };
        }

        match fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<Settings>(&text) {
                Ok(mut settings) => {
                    let had_cities = !settings.cities.is_empty();
                    let warnings = settings.normalize();
                    SettingsLoad {
                        migrated: !had_cities && !settings.cities.is_empty(),
                        settings,
                        warning: join_warnings(warnings),
                        modified,
                    }
                }
                Err(error) => SettingsLoad {
                    settings: Self::default(),
                    migrated: false,
                    warning: Some(format!(
                        "Settings file is invalid, so defaults are being used: {error}"
                    )),
                    modified,
                },
            },
            Err(error) => SettingsLoad {
                settings: Self::default(),
                migrated: false,
                warning: Some(format!(
                    "Could not read settings at {}: {error}",
                    path.display()
                )),
                modified,
            },
        }
    }

    fn normalize(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();

        self.city = self.city.trim().to_string();
        self.country = self.country.trim().to_string();

        self.timezone = self.timezone.trim().to_string();
        if self.timezone.is_empty() {
            self.timezone = "auto".into();
            warnings.push("timezone was empty, so auto is being used".into());
        }

        let unit = self.temperature_unit.trim().to_ascii_lowercase();
        self.temperature_unit = match unit.as_str() {
            "celsius" | "c" => "celsius".into(),
            "fahrenheit" | "f" => "fahrenheit".into(),
            _ => {
                warnings.push(format!(
                    "temperature_unit '{unit}' is invalid, so celsius is being used"
                ));
                default_unit()
            }
        };

        let language = self.language.trim().to_ascii_lowercase();
        self.language = match language.as_str() {
            "vi" | "vietnamese" | "tiếng việt" => "vi".into(),
            "en" | "english" => "en".into(),
            _ => {
                warnings.push(format!(
                    "language '{language}' is invalid, so vi is being used"
                ));
                default_language()
            }
        };

        let theme = self.theme.trim().to_ascii_lowercase();
        self.theme = match theme.as_str() {
            "light" | "sáng" => "light".into(),
            "dark" | "tối" => "dark".into(),
            "system" | "auto" | "windows" | "theo windows" => "system".into(),
            _ => {
                warnings.push(format!("theme '{theme}' is invalid, so dark is being used"));
                default_theme()
            }
        };

        self.board_style = match BoardStyle::parse(&self.board_style) {
            Some(style) => style.code().into(),
            None => {
                let old = self.board_style.trim().to_ascii_lowercase();
                let problem = if BoardStyle::REMOVED.contains(&old.as_str()) {
                    "no longer supported"
                } else {
                    "invalid"
                };
                warnings.push(format!(
                    "board_style '{}' is {problem}, so circle is being used",
                    self.board_style.trim()
                ));
                default_board_style()
            }
        };

        let clamped = self.refresh_minutes.clamp(5, 24 * 60);
        if clamped != self.refresh_minutes {
            warnings.push(format!(
                "refresh_minutes was {}, so {clamped} is being used",
                self.refresh_minutes
            ));
            self.refresh_minutes = clamped;
        }

        match (self.latitude, self.longitude) {
            (Some(latitude), Some(longitude))
                if latitude.is_finite()
                    && (-90.0..=90.0).contains(&latitude)
                    && longitude.is_finite()
                    && (-180.0..=180.0).contains(&longitude) => {}
            (None, None) => {}
            _ => {
                self.latitude = None;
                self.longitude = None;
                warnings.push("invalid or incomplete coordinates were discarded".into());
            }
        }

        if self.city.is_empty() && self.latitude.is_some() {
            self.city = UNNAMED_LOCATION.into();
        }

        self.normalize_cities();
        warnings
    }

    /// Drop unusable and repeated entries, and bring the list in line with the
    /// location fields. Those win, so a file from before the list keeps its
    /// city, as the first entry, and one edited by hand works too.
    fn normalize_cities(&mut self) {
        let mut list = CityList::default();
        for mut city in std::mem::take(&mut self.cities) {
            if city.normalize() {
                let _ = list.add(city);
            }
        }
        if self.has_location() {
            let shown = self.shown_city();
            let exact = list.cities.iter().position(|saved| saved.is_entry(&shown));
            list.active = match exact {
                Some(index) => index,
                None => list.add(shown.clone()).unwrap_or_else(|index| index),
            };
            let entry = &mut list.cities[list.active];
            // Names found for another spelling would hide the new one.
            let same = entry.is_entry(&shown) && entry.country == shown.country;
            *entry = SavedCity {
                region: std::mem::take(&mut entry.region),
                place_id: entry.place_id.filter(|_| same),
                names: entry.names.take().filter(|_| same),
                ..shown
            };
        }
        self.set_city_list(list);
    }

    fn shown_city(&self) -> SavedCity {
        SavedCity {
            city: self.city.clone(),
            country: self.country.clone(),
            region: String::new(),
            latitude: self.latitude,
            longitude: self.longitude,
            timezone: self.timezone.clone(),
            place_id: None,
            names: None,
        }
    }

    /// Name of the shown city in the UI language, empty without a city.
    fn shown_name(&self) -> String {
        let list = self.city_list();
        match list.cities.get(list.active) {
            Some(city) => city.names_in(&self.language).city,
            None => display_place_name(&self.city, &self.language),
        }
    }

    fn city_list(&self) -> CityList {
        let shown = self.shown_city();
        let active = self.cities.iter().position(|saved| saved.is_entry(&shown));
        CityList {
            cities: self.cities.clone(),
            active: active.unwrap_or(0),
        }
    }

    /// Store the list and show its active city.
    fn set_city_list(&mut self, list: CityList) {
        if let Some(city) = list.cities.get(list.active) {
            self.city = city.city.clone();
            self.country = city.country.clone();
            self.latitude = city.latitude;
            self.longitude = city.longitude;
            self.timezone = city.timezone.clone();
        }
        self.cities = list.cities;
    }

    fn unit_symbol(&self) -> &'static str {
        if self.temperature_unit == "fahrenheit" {
            "F"
        } else {
            "C"
        }
    }

    fn has_location(&self) -> bool {
        !self.city.trim().is_empty() || (self.latitude.is_some() && self.longitude.is_some())
    }

    fn matches_snapshot(&self, snapshot: &WeatherSnapshot) -> bool {
        let city_matches = if snapshot.requested_city.is_empty() {
            snapshot.city.eq_ignore_ascii_case(self.city.trim())
        } else {
            snapshot
                .requested_city
                .eq_ignore_ascii_case(self.city.trim())
        };
        let timezone_matches = self.timezone.eq_ignore_ascii_case("auto")
            || snapshot.timezone.eq_ignore_ascii_case(&self.timezone);
        let unit_matches = snapshot
            .temperature_unit
            .eq_ignore_ascii_case(&self.temperature_unit);
        let country_matches = self.country.trim().is_empty()
            || snapshot
                .requested_country
                .eq_ignore_ascii_case(self.country.trim());
        let coordinates_match = match (
            self.latitude,
            self.longitude,
            snapshot.requested_latitude,
            snapshot.requested_longitude,
        ) {
            (Some(lat), Some(lon), Some(cached_lat), Some(cached_lon)) => {
                (lat - cached_lat).abs() < 0.000_001 && (lon - cached_lon).abs() < 0.000_001
            }
            (None, None, None, None) => true,
            (None, None, Some(_), Some(_)) => true,
            _ => false,
        };
        city_matches && country_matches && coordinates_match && timezone_matches && unit_matches
    }
}

#[derive(Debug, Clone)]
struct SettingsDraft {
    list: CityList,
    start_with_windows: bool,
    language: String,
    temperature_unit: String,
    theme: String,
    board_style: String,
}

impl Default for SettingsDraft {
    fn default() -> Self {
        Self {
            list: CityList::default(),
            start_with_windows: false,
            language: default_language(),
            temperature_unit: default_unit(),
            theme: default_theme(),
            board_style: default_board_style(),
        }
    }
}

impl SettingsDraft {
    fn of(settings: &Settings, start_with_windows: bool) -> Self {
        Self {
            list: settings.city_list(),
            start_with_windows,
            language: settings.language.clone(),
            temperature_unit: settings.temperature_unit.clone(),
            theme: settings.theme.clone(),
            board_style: settings.board_style.clone(),
        }
    }
}

/// Which form searches for cities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorPlace {
    /// Settings of the classic board. New cities wait for Save there.
    Settings,
    /// Cities of the circle board. Changes are saved at once.
    Cities,
}

#[derive(Debug, Default)]
struct SettingsEditor {
    open: bool,
    draft: SettingsDraft,
    search_query: String,
    search_debounce_since: Option<Instant>,
    search_generation: u64,
    results: Vec<weather::CityResult>,
    busy: Option<SettingsBusy>,
    status: String,
    status_is_error: bool,
    /// City to scroll to in the list, e.g. the one just added.
    reveal_city: Option<usize>,
}

impl SettingsEditor {
    /// Put a found place into the draft list and say what happened. `note`
    /// replaces the usual message.
    fn add_city(&mut self, city: SavedCity, note: Option<String>) {
        let added = self.draft.list.add(city);
        let labels = city_labels(&self.draft.list.cities, &self.draft.language);
        let next = tr(
            &self.draft.language,
            "Bấm Lưu để áp dụng.",
            "Click Save to apply it.",
        )
        .to_owned();
        self.report_added(labels, added, note, &next);
    }

    /// Say what became of a found place. `labels` are the cities in the list
    /// and `next` is what the user can do now.
    fn report_added(
        &mut self,
        mut labels: Vec<String>,
        added: std::result::Result<usize, usize>,
        note: Option<String>,
        next: &str,
    ) {
        let index = added.unwrap_or_else(|index| index);
        let language = self.draft.language.clone();
        let label = labels.swap_remove(index);
        self.status = match (added, note) {
            (Ok(_), Some(note)) => note,
            (Ok(_), None) => format!("{} {label}. {next}", tr(&language, "Đã thêm", "Added"))
                .trim_end()
                .to_owned(),
            (Err(_), _) => format!(
                "{}: {label}.",
                tr(&language, "Đã có trong danh sách", "Already in the list"),
            ),
        };
        self.status_is_error = added.is_err();
        self.reveal_city = Some(index);
        self.search_debounce_since = None;
        self.search_query.clear();
        self.results.clear();
    }

    /// Start over with the saved settings. A location request that is still
    /// running keeps its message.
    fn load(&mut self, draft: SettingsDraft) {
        self.stop_search();
        self.reveal_city = Some(draft.list.active);
        self.draft = draft;
        self.search_query.clear();
        self.results.clear();
        // A finished save must not leave "Saving..." behind on reopen.
        if self.busy == Some(SettingsBusy::Saving) {
            self.busy = None;
        }
        if self.busy.is_none() {
            self.status.clear();
            self.status_is_error = false;
        }
    }

    /// Forget a search that is waiting or running.
    fn stop_search(&mut self) {
        self.search_debounce_since = None;
        self.search_generation = self.search_generation.wrapping_add(1);
        if self.busy == Some(SettingsBusy::Searching) {
            self.busy = None;
        }
    }

    /// What is going on, while something is.
    fn progress(&self) -> Option<&str> {
        let lang = &self.draft.language;
        let message = match self.busy? {
            SettingsBusy::Searching => tr(lang, "Đang tìm...", "Searching..."),
            SettingsBusy::Locating => tr(
                lang,
                "Đang chờ vị trí từ Windows...",
                "Waiting for Windows location...",
            ),
            SettingsBusy::Saving => tr(lang, "Đang lưu...", "Saving..."),
        };
        Some(if self.status.is_empty() {
            message
        } else {
            &self.status
        })
    }

    fn fail(&mut self, status: impl Into<String>) {
        self.busy = None;
        self.status = status.into();
        self.status_is_error = true;
    }

    fn search_finished(
        &mut self,
        generation: u64,
        result: std::result::Result<Vec<weather::CityResult>, String>,
    ) {
        if generation != self.search_generation {
            return;
        }
        let lang = self.draft.language.clone();
        match result {
            Ok(results) => {
                self.busy = None;
                self.status = if results.is_empty() {
                    tr(
                        &lang,
                        "Không tìm thấy thành phố phù hợp.",
                        "No matching cities found.",
                    )
                    .into()
                } else {
                    format!(
                        "{} {} {}.",
                        tr(&lang, "Tìm thấy", "Found"),
                        results.len(),
                        tr(&lang, "vị trí phù hợp", "matching locations"),
                    )
                };
                self.status_is_error = false;
                self.results = results;
            }
            Err(error) => {
                self.fail(format!(
                    "{}: {error}",
                    tr(&lang, "Tìm thành phố thất bại", "City search failed")
                ));
                self.results.clear();
            }
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsBusy {
    Searching,
    Locating,
    Saving,
}

enum SettingsAction {
    SearchCities {
        place: EditorPlace,
        query: String,
        generation: u64,
        language: String,
    },
    UseLocation {
        place: EditorPlace,
        access: weather::LocationAccessRequest,
        language: String,
    },
    Save(SettingsDraft),
    /// Change the saved cities at once, without Save.
    AddCity(SavedCity),
    RemoveCity(SavedCity),
}

enum SettingsEvent {
    SearchFinished {
        place: EditorPlace,
        generation: u64,
        result: std::result::Result<Vec<weather::CityResult>, String>,
    },
    LocationFinished {
        place: EditorPlace,
        result: std::result::Result<weather::DetectedLocation, String>,
    },
}

fn begin_city_search(
    editor: &mut SettingsEditor,
    place: EditorPlace,
    query: String,
    action_tx: &Sender<SettingsAction>,
    language: &str,
) {
    editor.search_debounce_since = None;
    if query.trim().len() < 2 {
        editor.status = tr(
            language,
            "Nhập ít nhất hai ký tự để tìm.",
            "Enter at least two characters to search.",
        )
        .into();
        editor.status_is_error = true;
        return;
    }

    editor.search_generation = editor.search_generation.wrapping_add(1);
    let generation = editor.search_generation;
    editor.busy = Some(SettingsBusy::Searching);
    editor.status = format!("{} '{query}'...", tr(language, "Đang tìm", "Searching for"));
    editor.status_is_error = false;
    if action_tx
        .send(SettingsAction::SearchCities {
            place,
            query,
            generation,
            language: language.to_string(),
        })
        .is_err()
    {
        editor.busy = None;
        editor.status = tr(
            language,
            "Không bắt đầu được tìm kiếm thành phố.",
            "Could not start city search.",
        )
        .into();
        editor.status_is_error = true;
    }
}

/// One Settings button with exactly the context menu item shape and states.
fn settings_button(ui: &egui::Ui, rect: egui::Rect, enabled: bool, label: &str) -> egui::Response {
    settings_widget(ui, rect, enabled, egui::Button::new(label))
}

/// Same button for a two-way choice; the current one is lighter with a
/// brighter rim.
fn settings_choice(ui: &egui::Ui, rect: egui::Rect, selected: bool, label: &str) -> egui::Response {
    let mut button = egui::Button::new(label).selected(selected);
    if selected {
        button = button.stroke(egui::Stroke::new(1.0_f32, flyout_palette::CARD_STROKE()));
    }
    settings_widget(ui, rect, true, button)
}

/// Put a widget exactly into `rect` without moving the layout cursor, so
/// every row keeps its fixed height.
fn settings_widget(
    ui: &egui::Ui,
    rect: egui::Rect,
    enabled: bool,
    widget: impl egui::Widget,
) -> egui::Response {
    // Keyed by the place in the form: rows that come and go below must not change
    // it, nor may scrolling and sliding, which would lose the keyboard.
    let place = rect.min - ui.min_rect().min;
    let id = (place.x.round() as i32, place.y.round() as i32);
    let mut child = egui::Ui::new(
        ui.ctx().clone(),
        ui.id().with(id),
        egui::UiBuilder::new()
            .layer_id(ui.layer_id())
            .max_rect(rect)
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::LeftToRight,
            ))
            .style(ui.style().clone()),
    );
    // `Ui::new` starts opaque and enabled whatever the parent is.
    child.set_opacity(ui.opacity());
    // Inside a scrolling list it must not reach past the list.
    child.set_clip_rect(ui.clip_rect());
    if !ui.is_enabled() {
        freeze_ui(&mut child);
    }
    if !enabled {
        child.disable();
    }
    let response = child.add(widget);
    if response.gained_focus() {
        // Reached with Tab in a form that scrolls.
        response.scroll_to_me(None);
    }
    response
}

/// Stop taking input without the dimmed look of disabled widgets.
fn freeze_ui(ui: &mut egui::Ui) {
    let alpha = std::mem::replace(&mut ui.visuals_mut().disabled_alpha, 1.0);
    ui.disable();
    ui.visuals_mut().disabled_alpha = alpha;
}

const ROUND_BUTTON_SIZE: f32 = 24.0;
const ROUND_BUTTON_GAP: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoundIcon {
    Refresh,
    Settings,
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Round silver button of the window headers. The icons are vector shapes:
/// no symbol font is needed and they sit exactly in the middle.
fn round_button(
    ui: &mut egui::Ui,
    center: egui::Pos2,
    icon: RoundIcon,
    tooltip: &str,
) -> egui::Response {
    sized_round_button(ui, center, ROUND_BUTTON_SIZE, icon, true, tooltip)
}

fn sized_round_button(
    ui: &mut egui::Ui,
    center: egui::Pos2,
    size: f32,
    icon: RoundIcon,
    enabled: bool,
    tooltip: &str,
) -> egui::Response {
    let rect = egui::Rect::from_center_size(center, egui::Vec2::splat(size));
    // The normal padding would make the button taller than its circle.
    let padding = std::mem::replace(&mut ui.spacing_mut().button_padding, egui::Vec2::ZERO);
    let response = settings_widget(
        ui,
        rect,
        enabled,
        egui::Button::new("").corner_radius(egui::CornerRadius::same((size / 2.0) as u8)),
    )
    .on_hover_text(tooltip)
    .on_disabled_hover_text(tooltip);
    ui.spacing_mut().button_padding = padding;

    let painter = ui.painter();
    let scale = size / ROUND_BUTTON_SIZE;
    let color = flyout_palette::PRIMARY().gamma_multiply(if enabled { 1.0 } else { 0.35 });
    let stroke = egui::Stroke::new(1.6_f32 * scale, color);
    let line = |from: (f32, f32), to: (f32, f32)| {
        painter.line_segment(
            [
                center + egui::Vec2::from(from) * scale,
                center + egui::Vec2::from(to) * scale,
            ],
            stroke,
        );
    };
    match icon {
        RoundIcon::Close => {
            line((-4.0, -4.0), (4.0, 4.0));
            line((-4.0, 4.0), (4.0, -4.0));
        }
        RoundIcon::Minimize => line((-4.5, 0.0), (4.5, 0.0)),
        RoundIcon::Maximize | RoundIcon::Restore => {
            let window = |from: (f32, f32), to: (f32, f32)| {
                painter.rect_stroke(
                    egui::Rect::from_two_pos(
                        center + egui::Vec2::from(from) * scale,
                        center + egui::Vec2::from(to) * scale,
                    ),
                    egui::CornerRadius::same(2),
                    stroke,
                    egui::StrokeKind::Middle,
                );
            };
            if icon == RoundIcon::Maximize {
                window((-4.2, -4.2), (4.2, 4.2));
            } else {
                // The smaller window in front of the large one.
                window((-4.6, -2.0), (2.0, 4.6));
                line((-1.6, -4.6), (4.6, -4.6));
                line((4.6, -4.6), (4.6, 1.6));
            }
        }
        RoundIcon::Refresh => {
            let points: Vec<egui::Pos2> = (0..=24)
                .map(|step| {
                    let angle = -0.6 + step as f32 / 24.0 * std::f32::consts::TAU * 0.82;
                    center + egui::vec2(angle.cos(), angle.sin()) * 5.6
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
            let tip = center + egui::vec2(4.7, -3.7);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip,
                    tip + egui::vec2(-4.4, -0.6),
                    tip + egui::vec2(-0.6, 4.4),
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
        RoundIcon::Settings => {
            for step in 0..8 {
                let angle = step as f32 * std::f32::consts::FRAC_PI_4;
                let direction = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + direction * 4.4, center + direction * 7.0],
                    egui::Stroke::new(2.0_f32, color),
                );
            }
            painter.circle_stroke(center, 4.6, stroke);
            painter.circle_filled(center, 1.6, color);
        }
    }
    response
}

/// Check mark of the shown city, drawn like the round button icons.
fn paint_check(painter: &egui::Painter, center: egui::Pos2) {
    painter.add(egui::Shape::line(
        [(-4.5, 0.5), (-1.5, 3.5), (4.5, -3.5)]
            .map(|point| center + egui::Vec2::from(point))
            .to_vec(),
        egui::Stroke::new(1.8_f32, flyout_palette::PRIMARY()),
    ));
}

/// Text of one row in a city list, shortened to the row; the full name is
/// then the tooltip of `response`.
fn city_row_text(
    ui: &egui::Ui,
    row: egui::Rect,
    label: &str,
    active: bool,
    response: egui::Response,
) -> egui::Response {
    if active {
        paint_check(ui.painter(), egui::pos2(row.left() + 16.0, row.center().y));
    }
    let left = row.left() + 32.0;
    let text = single_line(
        ui.painter(),
        label,
        14.0,
        flyout_palette::PRIMARY(),
        row.right() - 10.0 - left,
    );
    let shortened = text.elided;
    ui.painter().galley(
        egui::pos2(left, row.center().y - text.size().y / 2.0),
        text,
        flyout_palette::PRIMARY(),
    );
    if shortened {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// `[x, y, width, height]` of the dropdown: below the header, centred on the
/// city name, inside both the main window and the work area.
fn city_menu_rect(
    work_area: (f64, f64, f64, f64),
    main: (f64, f64),
    main_size: (f64, f64),
    count: usize,
) -> [f32; 4] {
    let count = count.max(1) as f32;
    let top = (PANEL_HEADER_HEIGHT - 4.0) as f64;
    let width = (CITY_MENU_WIDTH as f64).min(main_size.0);
    let height = (CITY_MENU_PADDING * 2.0
        + count * CITY_MENU_ROW_HEIGHT
        + (count - 1.0) * CITY_MENU_ROW_GAP)
        .min(CITY_MENU_MAX_HEIGHT) as f64;
    let height = height.min(main_size.1 - top - PANEL_MARGIN as f64);
    let (x, y) = clamp_to_area(
        work_area,
        (main.0 + (main_size.0 - width) / 2.0, main.1 + top),
        (width, height),
    );
    [x, y, width, height].map(|value| value as f32)
}

/// Clickable rows of the saved cities; the active one is marked. Returns the
/// clicked entry.
fn city_rows(
    ui: &mut egui::Ui,
    labels: &[String],
    active: usize,
    scroll_bar: f32,
) -> Option<usize> {
    let mut chosen = None;
    for (index, label) in labels.iter().enumerate() {
        let (row, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width() - scroll_bar, CITY_MENU_ROW_HEIGHT),
            egui::Sense::click(),
        );
        let fill = if response.is_pointer_button_down_on() {
            flyout_palette::CONTROL_ACTIVE()
        } else if response.hovered() {
            flyout_palette::CONTROL_HOVER()
        } else if index == active {
            flyout_palette::CONTROL()
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(row, egui::CornerRadius::same(10), fill);
        if index == active {
            ui.painter().rect_stroke(
                row.shrink(0.5),
                egui::CornerRadius::same(10),
                egui::Stroke::new(1.0_f32, accent_border(true)),
                egui::StrokeKind::Inside,
            );
        }
        if city_row_text(ui, row, label, index == active, response).clicked() {
            chosen = Some(index);
        }
    }
    chosen
}

/// The city dropdown. Returns the clicked entry. `opened` differs for every
/// opening: the first frame then scrolls to the active city.
fn city_menu_panel(
    ctx: &egui::Context,
    labels: &[String],
    active: usize,
    opened: u64,
    glass: f32,
) -> Option<usize> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            apply_liquid_glass_visuals(ui);
            let card = ui.max_rect();
            paint_liquid_glass(ui.painter(), card, CITY_MENU_RADIUS, glass, true);
            let inner = card.shrink(CITY_MENU_PADDING);
            let step = CITY_MENU_ROW_HEIGHT + CITY_MENU_ROW_GAP;
            let content = labels.len() as f32 * step - CITY_MENU_ROW_GAP;
            // Room for the scroll bar, which floats over the content.
            let scroll_bar = if content > inner.height() + 0.5 {
                12.0
            } else {
                0.0
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.visuals_mut().clip_rect_margin = 0.0;
                ui.spacing_mut().item_spacing = egui::vec2(0.0, CITY_MENU_ROW_GAP);
                let mut area = egui::ScrollArea::vertical()
                    .id_salt(("city-menu", opened))
                    .auto_shrink([false, false]);
                let first = egui::Id::new("city-menu-opened");
                // Again after a new size: a window's first frame can have
                // another one than requested.
                let shown = (opened, inner.height().round() as i32);
                if ctx.data(|data| data.get_temp::<(u64, i32)>(first)) != Some(shown) {
                    ctx.data_mut(|data| data.insert_temp(first, shown));
                    let middle = active as f32 * step - (inner.height() - step) / 2.0;
                    area =
                        area.vertical_scroll_offset(middle.min(content - inner.height()).max(0.0));
                }
                area.show(ui, |ui| {
                    chosen = city_rows(ui, labels, active, scroll_bar);
                });
            });
        });
    chosen
}

/// One saved city with its remove button. Returns whether the name and whether
/// the button was clicked; only a `selectable` name reacts to the pointer.
#[allow(clippy::too_many_arguments)]
fn saved_city_row(
    ui: &mut egui::Ui,
    row: egui::Rect,
    index: usize,
    label: &str,
    active: bool,
    removable: bool,
    selectable: bool,
    language: &str,
) -> (bool, bool) {
    let text = row.with_max_x(row.right() - 28.0);
    let sense = if selectable {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let name = ui.interact(text, ui.id().with(("city", index)), sense);
    let fill = if selectable && name.is_pointer_button_down_on() {
        flyout_palette::CONTROL_ACTIVE()
    } else if active || (selectable && name.hovered()) {
        flyout_palette::CONTROL_HOVER()
    } else {
        flyout_palette::ROW_FILL()
    };
    ui.painter()
        .rect_filled(row, egui::CornerRadius::same(8), fill);
    if active {
        ui.painter().rect_stroke(
            row.shrink(0.5),
            egui::CornerRadius::same(8),
            egui::Stroke::new(1.0_f32, accent_border(true)),
            egui::StrokeKind::Inside,
        );
    }
    let name = city_row_text(ui, text, label, active, name);
    let tooltip = if removable {
        tr(language, "Xoá khỏi danh sách", "Remove from the list")
    } else {
        tr(
            language,
            "Cần giữ lại ít nhất một thành phố",
            "At least one city has to stay",
        )
    };
    let remove = sized_round_button(
        ui,
        egui::pos2(row.right() - 16.0, row.center().y),
        20.0,
        RoundIcon::Close,
        removable,
        tooltip,
    );
    (name.clicked(), remove.clicked())
}

/// The saved cities in Settings, each with a remove button.
fn settings_city_list(ui: &mut egui::Ui, editor: &mut SettingsEditor, language: &str) {
    let labels = city_labels(&editor.draft.list.cities, language);
    if labels.is_empty() {
        let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
        let text = single_line(
            ui.painter(),
            tr(
                language,
                "Chưa có. Tìm một thành phố ở trên để thêm.",
                "None yet. Search for a city above to add one.",
            ),
            13.0,
            flyout_palette::MUTED(),
            row.width(),
        );
        paint_centered(ui.painter(), row.center(), text);
        return;
    }
    let reveal = editor.reveal_city.take();
    let removable = labels.len() > 1;
    let mut removed = None;
    for (index, label) in labels.iter().enumerate() {
        if index > 0 {
            ui.add_space(SETTINGS_CITY_GAP);
        }
        let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
        if reveal == Some(index) {
            ui.scroll_to_rect(row, None);
        }
        let active = index == editor.draft.list.active;
        if saved_city_row(ui, row, index, label, active, removable, false, language).1 {
            removed = Some(index);
        }
    }
    if let Some(index) = removed {
        if editor.draft.list.remove(index) {
            editor.status = format!(
                "{} {}. {}",
                tr(language, "Đã xoá", "Removed"),
                labels[index],
                tr(language, "Bấm Lưu để áp dụng.", "Click Save to apply it."),
            );
            editor.status_is_error = false;
        }
    }
}

/// Progress arc. `egui::Spinner` repaints without a pause, and Windows then
/// never gets to paint the main window behind it, which runs the search, the
/// location request, Save and the tray commands.
fn settings_spinner(ui: &egui::Ui, center: egui::Pos2) {
    let start = ui.input(|input| input.time) as f32 * std::f32::consts::TAU;
    let points = (0..=20)
        .map(|step| center + 6.5 * egui::Vec2::angled(start + step as f32 * 0.22))
        .collect();
    ui.painter().add(egui::Shape::line(
        points,
        egui::Stroke::new(2.0_f32, flyout_palette::PRIMARY()),
    ));
    ui.ctx().request_repaint_after(Duration::from_millis(66));
}

/// Reserve the next full-width row.
fn settings_row(ui: &mut egui::Ui, height: f32) -> egui::Rect {
    ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    )
    .0
}

/// `rect` split into two equal buttons with the column gap between them.
fn settings_halves(rect: egui::Rect) -> [egui::Rect; 2] {
    let half = (rect.width() - SETTINGS_COLUMN_GAP) / 2.0;
    [
        egui::Rect::from_min_size(rect.min, egui::vec2(half, rect.height())),
        egui::Rect::from_min_max(
            egui::pos2(rect.right() - half, rect.top()),
            rect.right_bottom(),
        ),
    ]
}

fn settings_thirds(rect: egui::Rect) -> [egui::Rect; 3] {
    let width = (rect.width() - SETTINGS_COLUMN_GAP * 2.0) / 3.0;
    [0.0, 1.0, 2.0].map(|index| {
        egui::Rect::from_min_size(
            egui::pos2(
                rect.left() + index * (width + SETTINGS_COLUMN_GAP),
                rect.top(),
            ),
            egui::vec2(width, rect.height()),
        )
    })
}

fn settings_caption(ui: &egui::Ui, center: egui::Pos2, text: &str) {
    let text = single_line(
        ui.painter(),
        text,
        14.0,
        flyout_palette::SECONDARY(),
        f32::INFINITY,
    );
    paint_centered(ui.painter(), center, text);
}

/// Language, temperature unit, appearance and board style, with `gap` below
/// every row.
fn settings_options(ui: &mut egui::Ui, draft: &mut SettingsDraft, gap: f32) {
    // The rows follow the draft language, so picking one previews it.
    let lang = draft.language.clone();
    // Language on the left and temperature on the right share one row.
    let captions = settings_row(ui, SETTINGS_CAPTION_HEIGHT);
    ui.add_space(SETTINGS_CAPTION_GAP);
    let choices = settings_row(ui, GLASS_BUTTON_HEIGHT);
    ui.add_space(gap);
    let languages = choices.with_max_x(choices.left() + choices.width() * 0.56);
    let units = choices.with_min_x(choices.right() - choices.width() * 0.37);
    for (group, text) in [
        (languages, tr(&lang, "Ngôn ngữ", "Language")),
        (units, tr(&lang, "Nhiệt độ", "Temperature")),
    ] {
        settings_caption(ui, egui::pos2(group.center().x, captions.center().y), text);
    }
    let [vietnamese, english] = settings_halves(languages);
    let [celsius, fahrenheit] = settings_halves(units);
    for (rect, label, code) in [(vietnamese, "Tiếng Việt", "vi"), (english, "English", "en")] {
        let selected = is_vi(&draft.language) == (code == "vi");
        if settings_choice(ui, rect, selected, label).clicked() {
            draft.language = code.into();
        }
    }
    for (rect, label, unit) in [(celsius, "°C", "celsius"), (fahrenheit, "°F", "fahrenheit")] {
        let selected = (draft.temperature_unit == "fahrenheit") == (unit == "fahrenheit");
        if settings_choice(ui, rect, selected, label).clicked() {
            draft.temperature_unit = unit.into();
        }
    }

    // Appearance previews at once on every surface; it is only
    // kept if the user presses Save, like the language above.
    let theme_caption = settings_row(ui, SETTINGS_CAPTION_HEIGHT);
    settings_caption(
        ui,
        theme_caption.center(),
        tr(&lang, "Giao diện", "Appearance"),
    );
    ui.add_space(SETTINGS_CAPTION_GAP);
    let theme_row = settings_row(ui, GLASS_BUTTON_HEIGHT);
    ui.add_space(gap);
    for (rect, (label, theme)) in settings_thirds(theme_row).into_iter().zip([
        (tr(&lang, "Sáng", "Light"), "light"),
        (tr(&lang, "Tối", "Dark"), "dark"),
        (tr(&lang, "Theo Windows", "System"), "system"),
    ]) {
        let selected = draft.theme == theme;
        if settings_choice(ui, rect, selected, label).clicked() {
            draft.theme = theme.into();
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    // The board also previews at once, like the appearance.
    let board_caption = settings_row(ui, SETTINGS_CAPTION_HEIGHT);
    settings_caption(
        ui,
        board_caption.center(),
        tr(&lang, "Kiểu bảng chính", "Main board style"),
    );
    ui.add_space(SETTINGS_CAPTION_GAP);
    let board_row = settings_row(ui, GLASS_BUTTON_HEIGHT);
    ui.add_space(gap);
    for (rect, style) in settings_halves(board_row).into_iter().zip(BoardStyle::ALL) {
        let selected = draft.board_style == style.code();
        if settings_choice(ui, rect, selected, style.label(&lang)).clicked() {
            draft.board_style = style.code().into();
            // The root viewport draws the board.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

/// Search field and button in one row. The search starts by itself shortly
/// after the last key.
fn city_search_row(
    ui: &egui::Ui,
    row: egui::Rect,
    editor: &mut SettingsEditor,
    place: EditorPlace,
    action_tx: &Sender<SettingsAction>,
    hint: &str,
) {
    let lang = editor.draft.language.clone();
    let button_rect = row.with_min_x(row.right() - 78.0);
    let field_rect = row.with_max_x(button_rect.left() - SETTINGS_COLUMN_GAP);
    let query_response = settings_widget(
        ui,
        field_rect,
        true,
        egui::TextEdit::singleline(&mut editor.search_query)
            // Fixed, so that it keeps the keyboard while a panel slides.
            .id(ui.id().with("city-search"))
            .hint_text(hint)
            .margin(egui::Margin::symmetric(12, 4))
            .min_size(egui::vec2(0.0, GLASS_BUTTON_HEIGHT))
            .vertical_align(egui::Align::Center)
            .desired_width(field_rect.width() - 24.0),
    );
    if query_response.changed() {
        let can_search = !matches!(
            editor.busy,
            Some(SettingsBusy::Locating | SettingsBusy::Saving)
        );
        editor.search_generation = editor.search_generation.wrapping_add(1);
        editor.search_debounce_since =
            (can_search && editor.search_query.trim().len() >= 2).then(Instant::now);
        editor.results.clear();
        editor.status.clear();
        editor.status_is_error = false;
        if editor.busy == Some(SettingsBusy::Searching) {
            editor.busy = None;
        }
    }
    let search_enabled = editor.busy.is_none();
    let search_clicked =
        settings_button(ui, button_rect, search_enabled, tr(&lang, "Tìm", "Search")).clicked();
    if search_clicked {
        let query = editor.search_query.trim().to_string();
        begin_city_search(editor, place, query, action_tx, &lang);
    }

    if let Some(since) = editor.search_debounce_since {
        let debounce = Duration::from_millis(350);
        let remaining = debounce.saturating_sub(since.elapsed());
        if remaining.is_zero() {
            let query = editor.search_query.trim().to_string();
            begin_city_search(editor, place, query, action_tx, &lang);
        } else {
            ui.ctx().request_repaint_after(remaining);
        }
    }
}

fn location_button(
    ui: &egui::Ui,
    rect: egui::Rect,
    editor: &mut SettingsEditor,
    place: EditorPlace,
    action_tx: &Sender<SettingsAction>,
) {
    let lang = editor.draft.language.clone();
    let location_clicked = settings_button(
        ui,
        rect,
        editor.busy.is_none(),
        tr(&lang, "Dùng vị trí của tôi", "Use my location"),
    )
    .clicked();
    if location_clicked {
        match weather::begin_location_access() {
            Ok(access) => {
                editor.busy = Some(SettingsBusy::Locating);
                editor.status = tr(
                    &lang,
                    "Đang yêu cầu vị trí từ Windows...",
                    "Requesting location from Windows...",
                )
                .into();
                editor.status_is_error = false;
                if action_tx
                    .send(SettingsAction::UseLocation {
                        place,
                        access,
                        language: lang.clone(),
                    })
                    .is_err()
                {
                    editor.fail(tr(
                        &lang,
                        "Không bắt đầu được xác định vị trí.",
                        "Could not start location detection.",
                    ));
                }
            }
            Err(error) => {
                editor.status = format!(
                    "{}: {error:#}",
                    tr(
                        &lang,
                        "Không yêu cầu được quyền vị trí",
                        "Could not request location permission"
                    )
                );
                editor.status_is_error = true;
            }
        }
    }
}

fn startup_checkbox(ui: &mut egui::Ui, row: egui::Rect, editor: &mut SettingsEditor) {
    let lang = editor.draft.language.clone();
    // A square box: the round one of the buttons looks like a
    // radio button.
    let style = Arc::clone(ui.style());
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.corner_radius = egui::CornerRadius::same(4);
        state.fg_stroke.width = 2.0;
    }
    ui.spacing_mut().icon_width = 18.0;
    ui.spacing_mut().icon_width_inner = 11.0;
    ui.spacing_mut().icon_spacing = 8.0;
    settings_widget(
        ui,
        egui::Rect::from_center_size(row.center(), egui::vec2(220.0, SETTINGS_CHECK_HEIGHT)),
        editor.busy != Some(SettingsBusy::Saving),
        egui::Checkbox::new(
            &mut editor.draft.start_with_windows,
            tr(&lang, "Khởi động cùng Windows", "Start with Windows"),
        ),
    );
    ui.set_style(style);
}

fn save_button(
    ui: &egui::Ui,
    rect: egui::Rect,
    editor: &mut SettingsEditor,
    action_tx: &Sender<SettingsAction>,
) {
    let lang = editor.draft.language.clone();
    let save_enabled = editor.busy.is_none();
    if settings_button(ui, rect, save_enabled, tr(&lang, "Lưu", "Save")).clicked() {
        editor.busy = Some(SettingsBusy::Saving);
        editor.status = tr(&lang, "Đang lưu...", "Saving...").into();
        editor.status_is_error = false;
        if action_tx
            .send(SettingsAction::Save(editor.draft.clone()))
            .is_err()
        {
            editor.fail(tr(
                &lang,
                "Không lưu được cài đặt.",
                "Could not save settings.",
            ));
        }
    }
}

/// About content. Returns true when its close button was clicked.
/// Buttons side by side across `area`, each as wide as its text needs plus an
/// equal share of the rest. Returns the clicked one.
fn update_buttons(
    ui: &egui::Ui,
    area: egui::Rect,
    actions: &[UpdateAction],
    language: &str,
) -> Option<UpdateAction> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let widths: Vec<f32> = actions
        .iter()
        .map(|action| {
            let text = action.label(language).to_owned();
            let text = ui
                .painter()
                .layout_no_wrap(text, font.clone(), egui::Color32::WHITE);
            text.size().x
        })
        .collect();
    let gaps = SETTINGS_COLUMN_GAP * actions.len().saturating_sub(1) as f32;
    let spare = area.width() - gaps - widths.iter().sum::<f32>();
    let padding = spare / actions.len().max(1) as f32;
    let mut left = area.left();
    let mut clicked = None;
    for (action, width) in actions.iter().zip(widths) {
        let rect = egui::Rect::from_min_size(
            egui::pos2(left, area.top()),
            egui::vec2(width + padding, area.height()),
        );
        left = rect.right() + SETTINGS_COLUMN_GAP;
        if settings_button(ui, rect, true, action.label(language)).clicked() {
            clicked = Some(*action);
        }
    }
    clicked
}

/// Status, download progress and buttons, always of the same height.
fn update_section(ui: &mut egui::Ui, updater: &Updater, language: &str) -> Option<UpdateAction> {
    let status = settings_row(ui, 38.0);
    let color = if matches!(updater.phase(), update::Phase::Failed(_)) {
        ui.visuals().error_fg_color
    } else {
        flyout_palette::PRIMARY()
    };
    let mut job = egui::text::LayoutJob::simple(
        updater.status(language),
        egui::FontId::proportional(13.0),
        color,
        status.width(),
    );
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let text = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(status.center().x, status.center().y - text.size().y / 2.0),
        text,
        color,
    );
    ui.add_space(8.0);
    let bar = settings_row(ui, 6.0);
    if let Some(share) = updater.download_share() {
        let radius = egui::CornerRadius::same(3);
        ui.painter()
            .rect_filled(bar, radius, flyout_palette::CONTROL());
        let done = egui::Rect::from_min_size(
            bar.min,
            egui::vec2((bar.width() * share).max(6.0), bar.height()),
        );
        ui.painter()
            .rect_filled(done, radius, flyout_palette::CARD_STROKE());
    }
    ui.add_space(10.0);
    let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
    update_buttons(ui, row, updater.actions(), language)
}

/// Returns whether to close the window, and the clicked update button.
fn about_panel(
    ctx: &egui::Context,
    language: &str,
    updater: &Updater,
    glass: f32,
) -> (bool, Option<UpdateAction>) {
    let mut action = None;
    let mut close = false;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::same(30)),
        )
        .show(ctx, |ui| {
            apply_liquid_glass_visuals(ui);
            let card = ui.max_rect().expand(30.0 - ABOUT_INSET);
            paint_liquid_glass(
                ui.painter(),
                card,
                22.0,
                glass,
                ctx.input(|input| input.viewport().focused).unwrap_or(true),
            );
            ui.painter().rect_filled(
                card.shrink(8.0),
                egui::CornerRadius::same(14),
                glass_card_fill(glass),
            );
            let background_drag = ui.interact(
                card,
                ui.id().with("about_drag_background"),
                egui::Sense::drag(),
            );
            if background_drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let header = settings_row(ui, GLASS_BUTTON_HEIGHT);
            let title = single_line(
                ui.painter(),
                tr(language, "Giới thiệu", "About"),
                22.0,
                flyout_palette::PRIMARY(),
                header.width() - 36.0,
            );
            ui.painter().galley(
                egui::pos2(header.left(), header.center().y - title.size().y / 2.0),
                title,
                flyout_palette::PRIMARY(),
            );
            if round_button(
                ui,
                egui::pos2(header.right() - ROUND_BUTTON_SIZE / 2.0, header.center().y),
                RoundIcon::Close,
                tr(language, "Đóng Giới thiệu", "Close About"),
            )
            .clicked()
            {
                close = true;
            }
            ui.add_space(SETTINGS_ROW_GAP);
            let line = settings_row(ui, 1.0);
            ui.painter()
                .rect_filled(line, 0.0, flyout_palette::DIVIDER());
            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("WeatherWidget")
                        .size(28.0)
                        .strong()
                        .color(flyout_palette::PRIMARY()),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}",
                        tr(language, "Phiên bản", "Version"),
                        env!("CARGO_PKG_VERSION")
                    ))
                    .size(14.0)
                    .color(flyout_palette::SECONDARY()),
                );
                ui.add_space(14.0);
                ui.label(
                    egui::RichText::new(tr(
                        language,
                        "Ứng dụng thời tiết gọn nhẹ cho Windows, hiển thị nhiệt độ ở khay hệ thống và dự báo theo giờ, theo ngày.",
                        "A lightweight Windows weather app with the temperature in the system tray and hourly and daily forecasts.",
                    ))
                    .size(14.0)
                    .color(flyout_palette::PRIMARY()),
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{}: Quoc (Nanichoke)",
                        tr(language, "Tác giả", "Author")
                    ))
                    .size(15.0)
                    .strong()
                    .color(flyout_palette::PRIMARY()),
                );
                ui.add_space(6.0);
                ui.hyperlink_to(
                    "github.com/Nanichoke",
                    "https://github.com/Nanichoke",
                );
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(tr(
                        language,
                        "Dữ liệu thời tiết: Open-Meteo",
                        "Weather data: Open-Meteo",
                    ))
                    .size(13.0)
                    .color(flyout_palette::SECONDARY()),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(tr(
                        language,
                        "Giấy phép: MIT",
                        "Licence: MIT",
                    ))
                    .size(13.0)
                    .color(flyout_palette::SECONDARY()),
                );
            });
            ui.add_space(16.0);
            let line = settings_row(ui, 1.0);
            ui.painter()
                .rect_filled(line, 0.0, flyout_palette::DIVIDER());
            ui.add_space(8.0);
            action = update_section(ui, updater, language);
        });
    (close, action)
}

fn join_warnings(warnings: Vec<String>) -> Option<String> {
    if warnings.is_empty() {
        None
    } else {
        Some(format!("Settings adjusted: {}", warnings.join("; ")))
    }
}

fn write_default_settings(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    let text = toml::to_string_pretty(&Settings::default())
        .context("could not serialize default settings")?;
    fs::write(path, text).with_context(|| format!("could not write {}", path.display()))
}

fn save_settings_file(path: &Path, settings: &Settings) -> Result<()> {
    let parent = path
        .parent()
        .context("settings path has no parent folder")?;
    fs::create_dir_all(parent).with_context(|| format!("could not create {}", parent.display()))?;
    let contents = toml::to_string_pretty(settings).context("could not serialize settings")?;
    let temporary = parent.join(format!(".settings-{}.tmp", std::process::id()));
    fs::write(&temporary, contents)
        .with_context(|| format!("could not write {}", temporary.display()))?;

    replace_file(&temporary, path)
}

/// Atomically move a finished temporary file over `path`.
fn replace_file(temporary: &Path, path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let replaced = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        let error = std::io::Error::last_os_error();
        let _ = fs::remove_file(temporary);
        return Err(error).with_context(|| format!("could not replace {}", path.display()));
    }
    Ok(())
}

/// Where the user left the weather window and how large, while it was not
/// maximized. This is no setting: it lives in a small file of its own, so that
/// moving the window never writes over a hand-edited settings file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct BoardPlace {
    /// Top left corner in physical pixels. The window opens in the middle of
    /// the screen until it has been moved.
    #[serde(default)]
    corner: Option<(f64, f64)>,
    /// In points.
    #[serde(default)]
    size: Option<(f64, f64)>,
}

impl BoardPlace {
    /// Anything missing or damaged is as if it had never been saved.
    fn load(path: &Path) -> Self {
        let usable = |pair: &(f64, f64)| pair.0.is_finite() && pair.1.is_finite();
        let saved = fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str::<Self>(&text).ok())
            .unwrap_or_default();
        Self {
            corner: saved.corner.filter(usable),
            size: saved
                .size
                .filter(|size| usable(size) && size.0 > 0.0 && size.1 > 0.0),
        }
    }

    fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string(self).context("could not serialize the window place")?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, text)
            .with_context(|| format!("could not write {}", temporary.display()))?;
        replace_file(&temporary, path)
    }
}

struct AppPaths {
    settings: PathBuf,
    /// See `BoardPlace`.
    place: PathBuf,
    /// The single cache file of versions before the city list; every city now
    /// has its own beside it.
    cache: PathBuf,
    log: PathBuf,
    /// Downloads of new versions.
    updates: PathBuf,
}

fn app_paths() -> AppPaths {
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let app_dir = env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .map(|appdata| appdata.join("WeatherWidget"))
        .unwrap_or_else(|| exe_dir.clone());

    let settings = app_dir.join("settings.toml");
    let cache = app_dir.join("cache").join("weather.json");
    let log = app_dir.join("weatherwidget.log");
    let updates = app_dir.join("updates");

    // Copilot's first version stored both files beside the executable. Migrate
    // them once so an existing city/cache is not lost when the app moves out
    // of target\release.
    migrate_file(&exe_dir.join("settings.toml"), &settings);
    migrate_file(&exe_dir.join("cache").join("weather.json"), &cache);

    AppPaths {
        settings,
        place: app_dir.join("window.toml"),
        cache,
        log,
        updates,
    }
}

fn migrate_file(source: &Path, destination: &Path) {
    if source == destination || destination.exists() || !source.exists() {
        return;
    }
    if let Some(parent) = destination.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let _ = fs::copy(source, destination);
}

fn load_cache(path: &Path) -> Option<WeatherSnapshot> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Cache file of one city, in the folder of the old single `cache` file.
fn city_cache_path(cache: &Path, city: &SavedCity) -> PathBuf {
    let name = match city.coordinates() {
        Some((latitude, longitude)) => format!("weather-{latitude:.4}_{longitude:.4}.json"),
        None => {
            // FNV-1a: names can hold characters a file name cannot.
            let key = format!("{},{}", place_key(&city.city), place_key(&city.country));
            let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3)
            });
            format!("weather-{hash:016x}.json")
        }
    };
    cache.with_file_name(name)
}

/// Cached weather of the shown city. The old single file is still read, but
/// like the city's own file only when its content belongs to that city.
/// Write the settings with another city list. Removed cities leave no weather
/// behind.
fn save_city_list(
    settings: &Settings,
    list: CityList,
    path: &Path,
    cache: &Path,
) -> Result<(Settings, Vec<String>)> {
    let mut changed = settings.clone();
    changed.set_city_list(list);
    let warnings = changed.normalize();
    save_settings_file(path, &changed)?;
    remove_unused_caches(cache, settings, &changed);
    Ok((changed, warnings))
}

fn remove_unused_caches(cache: &Path, before: &Settings, after: &Settings) {
    for city in &before.cities {
        if !after.cities.iter().any(|kept| kept.same_place(city)) {
            let _ = fs::remove_file(city_cache_path(cache, city));
        }
    }
}

fn load_city_cache(cache: &Path, settings: &Settings) -> Option<WeatherSnapshot> {
    [
        city_cache_path(cache, &settings.shown_city()),
        cache.to_path_buf(),
    ]
    .iter()
    .filter_map(|path| load_cache(path))
    .find(|snapshot| settings.matches_snapshot(snapshot))
}

fn save_cache(path: &Path, snapshot: &WeatherSnapshot) -> Result<()> {
    // Requests of two cities can finish at the same time.
    static SAVES: AtomicU64 = AtomicU64::new(0);

    let parent = path.parent().context("cache path has no parent folder")?;
    fs::create_dir_all(parent).with_context(|| format!("could not create {}", parent.display()))?;
    let text = serde_json::to_string_pretty(snapshot).context("could not serialize cache")?;
    let temporary = parent.join(format!(
        ".weather-{}-{}.tmp",
        std::process::id(),
        SAVES.fetch_add(1, Ordering::SeqCst)
    ));
    fs::write(&temporary, text)
        .with_context(|| format!("could not write {}", temporary.display()))?;
    replace_file(&temporary, path)
}

/// Append one timestamped line to the diagnostic log. Refresh runs on a
/// background thread and the flyout may be hidden, so without this file a
/// failed fetch is indistinguishable from a UI that never woke up.
fn append_log(path: &Path, message: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            file,
            "[{}] {message}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        );
    }
}

fn format_optional_percent(value: Option<u8>) -> String {
    value
        .map(|value| format!("{value}%"))
        .unwrap_or_else(|| "--".into())
}

fn format_optional_wind(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:.0} km/h"))
        .unwrap_or_else(|| "--".into())
}

/// Appearance shared by every egui surface. The root update refreshes
/// these values from the saved/draft theme and from Windows itself, so a
/// deferred viewport never has to guess which palette its parent chose.
/// Accent colours are packed `0xAARRGGBB`; zero means Windows gave us no
/// usable accent and the neutral rim below is used instead.
static UI_LIGHT_THEME: AtomicBool = AtomicBool::new(false);
static UI_ACCENT: AtomicU32 = AtomicU32::new(0);
static UI_ACCENT_INACTIVE: AtomicU32 = AtomicU32::new(0);

fn set_ui_appearance(light: bool, accent: Option<egui::Color32>, inactive: Option<egui::Color32>) {
    UI_LIGHT_THEME.store(light, Ordering::SeqCst);
    let pack = |color: Option<egui::Color32>| {
        color.map_or(0, |color| {
            0xFF00_0000 | ((color.r() as u32) << 16) | ((color.g() as u32) << 8) | color.b() as u32
        })
    };
    UI_ACCENT.store(pack(accent), Ordering::SeqCst);
    UI_ACCENT_INACTIVE.store(pack(inactive), Ordering::SeqCst);
}

fn ui_light_theme() -> bool {
    UI_LIGHT_THEME.load(Ordering::SeqCst)
}

fn packed_accent(value: u32) -> Option<egui::Color32> {
    (value != 0).then(|| {
        egui::Color32::from_rgb(
            ((value >> 16) & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            (value & 0xFF) as u8,
        )
    })
}

/// The Windows accent for a card rim. Focused cards use the accent itself;
/// inactive cards use Windows' inactive accent when it has one, otherwise
/// the same hue at lower alpha. No accent at all falls back to the neutral
/// rim each theme had before.
fn accent_border(focused: bool) -> egui::Color32 {
    let active = packed_accent(UI_ACCENT.load(Ordering::SeqCst));
    let inactive = packed_accent(UI_ACCENT_INACTIVE.load(Ordering::SeqCst));
    let neutral = if ui_light_theme() {
        egui::Color32::from_rgba_unmultiplied(96, 104, 116, if focused { 190 } else { 130 })
    } else {
        egui::Color32::from_rgba_unmultiplied(235, 235, 235, if focused { 220 } else { 130 })
    };
    match (focused, active, inactive) {
        (true, Some(color), _) => color.gamma_multiply(0.96),
        (false, _, Some(color)) => color.gamma_multiply(0.72),
        (false, Some(color), None) => color.gamma_multiply(0.58),
        _ => neutral,
    }
}

/// Frosted liquid-glass palette for the current theme. Dark keeps the
/// smoked neutral card and white text it always had. Light is a genuinely
/// pale frost with dark text/icons and only slightly darker inner cards,
/// so it stays readable over both a white page and a dark wallpaper once
/// the backdrop blur is behind it. The only saturated colour either theme
/// adds is the Windows accent rim.
#[allow(non_snake_case)]
mod flyout_palette {
    use super::{accent_border, ui_light_theme};
    use eframe::egui::Color32;

    fn pick(light: Color32, dark: Color32) -> Color32 {
        if ui_light_theme() {
            light
        } else {
            dark
        }
    }

    pub fn CARD() -> Color32 {
        pick(
            Color32::from_rgb(248, 249, 251),
            Color32::from_rgb(10, 10, 10),
        )
    }
    pub fn CARD_STROKE() -> Color32 {
        accent_border(true)
    }
    pub fn DIVIDER() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(14, 18, 24, 52),
            Color32::from_rgba_premultiplied(72, 72, 72, 72),
        )
    }
    pub fn CONTROL() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(255, 255, 255, 255),
            Color32::from_rgba_premultiplied(42, 42, 42, 42),
        )
    }
    pub fn CONTROL_HOVER() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(238, 242, 247, 255),
            Color32::from_rgba_premultiplied(68, 68, 68, 68),
        )
    }
    pub fn CONTROL_ACTIVE() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(220, 228, 238, 255),
            Color32::from_rgba_premultiplied(96, 96, 96, 96),
        )
    }
    pub fn INPUT() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(255, 255, 255, 255),
            Color32::from_rgba_premultiplied(58, 58, 58, 58),
        )
    }
    pub fn PRIMARY() -> Color32 {
        pick(
            Color32::from_rgb(24, 28, 34),
            Color32::from_rgb(255, 255, 255),
        )
    }
    pub fn SECONDARY() -> Color32 {
        pick(
            Color32::from_rgb(52, 58, 66),
            Color32::from_rgb(238, 238, 238),
        )
    }
    pub fn MUTED() -> Color32 {
        pick(
            Color32::from_rgb(82, 90, 100),
            Color32::from_rgb(218, 218, 218),
        )
    }
    pub fn RAIN() -> Color32 {
        pick(
            Color32::from_rgb(0, 102, 204),
            Color32::from_rgb(232, 232, 232),
        )
    }
    pub fn SUN() -> Color32 {
        pick(
            Color32::from_rgb(217, 119, 6),
            Color32::from_rgb(248, 248, 248),
        )
    }
    pub fn CLOUD() -> Color32 {
        pick(
            Color32::from_rgb(255, 255, 255),
            Color32::from_rgb(255, 255, 255),
        )
    }
    pub fn CLOUD_DARK() -> Color32 {
        pick(
            Color32::from_rgb(148, 163, 184),
            Color32::from_rgb(214, 214, 214),
        )
    }
    pub fn CLOUD_OUTLINE() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(36, 48, 64, 92),
            Color32::from_rgba_premultiplied(36, 36, 36, 36),
        )
    }
    pub fn MOON() -> Color32 {
        pick(
            Color32::from_rgb(100, 116, 139),
            Color32::from_rgb(245, 245, 245),
        )
    }
    pub fn HIGHLIGHT() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(15, 23, 42, 18),
            Color32::from_white_alpha(18),
        )
    }
    pub fn GUIDE() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(15, 23, 42, 34),
            Color32::from_white_alpha(22),
        )
    }
    pub fn METRIC_FILL() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(255, 255, 255, 150),
            Color32::from_white_alpha(10),
        )
    }
    pub fn ROW_FILL() -> Color32 {
        pick(
            Color32::from_rgba_premultiplied(255, 255, 255, 170),
            Color32::from_white_alpha(14),
        )
    }
}

/// Paint one main card. `glass` is 0.0 for the opaque card and 1.0 for
/// frosted glass over a confirmed native blur (see `glass_level`). The
/// outer rim is the Windows accent, drawn inside the same rounded rect as
/// the card: a native DWM border would be rectangular and would break the
/// glass corners. Focused cards get a slightly thicker, fuller rim.
fn paint_liquid_glass(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    glass: f32,
    focused: bool,
) {
    let radius = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    let corner = egui::CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    painter.rect_filled(rect, corner, glass_tint(glass));
    let rim_width = paint_accent_rim(painter, rect, radius, focused);
    if glass > 0.0 {
        // A second, much fainter line gives the rim some thickness. It is
        // white on the dark frost and a soft grey on the light frost.
        let inner = if ui_light_theme() {
            egui::Color32::from_rgba_unmultiplied(90, 100, 114, (34.0 * glass) as u8)
        } else {
            egui::Color32::from_white_alpha((20.0 * glass) as u8)
        };
        painter.rect_stroke(
            rect.shrink(rim_width + 0.5),
            egui::CornerRadius::same((radius - rim_width - 0.5).round().clamp(0.0, 255.0) as u8),
            egui::Stroke::new(1.0_f32, inner),
            egui::StrokeKind::Inside,
        );
    }
}

/// The coloured rim just inside the edge of a card, removed at the user's
/// request. Returns its width, now zero.
fn paint_accent_rim(_painter: &egui::Painter, _rect: egui::Rect, _radius: f32, _focused: bool) -> f32 {
    0.0
}

/// Frost over the blur. Dark is neutral smoke, dark enough for white text
/// on a white page; light is pale frost, dense enough for dark text over a
/// black page while the blurred colours still show through.
fn glass_tint(glass: f32) -> egui::Color32 {
    if ui_light_theme() {
        egui::Color32::from_rgb(248, 249, 251).lerp_to_gamma(
            egui::Color32::from_rgba_unmultiplied(248, 250, 252, 202),
            glass,
        )
    } else {
        egui::Color32::from_rgb(10, 10, 10).lerp_to_gamma(
            egui::Color32::from_rgba_unmultiplied(10, 10, 10, 178),
            glass,
        )
    }
}

/// Forecast/Settings inner card: a step away from the outer card in the
/// same theme, translucent on glass.
fn glass_card_fill(glass: f32) -> egui::Color32 {
    if ui_light_theme() {
        egui::Color32::from_rgb(236, 240, 245).lerp_to_gamma(
            egui::Color32::from_rgba_unmultiplied(238, 242, 247, 138),
            glass,
        )
    } else {
        egui::Color32::from_rgb(22, 26, 34).lerp_to_gamma(
            egui::Color32::from_rgba_unmultiplied(22, 26, 34, 110),
            glass,
        )
    }
}

/// Shared egui visuals for every frosted liquid-glass surface, so Settings
/// inputs and buttons match the flyout in either theme. Hover, focus/active
/// and disabled states stay distinct; selection and links take the Windows
/// accent instead of introducing another colour.
fn apply_liquid_glass_visuals(ui: &mut egui::Ui) {
    let light = ui_light_theme();
    let accent = accent_border(true);
    let visuals = ui.visuals_mut();
    visuals.dark_mode = !light;
    visuals.override_text_color = Some(flyout_palette::PRIMARY());
    visuals.weak_text_color = Some(flyout_palette::MUTED());
    visuals.hyperlink_color = accent;
    visuals.faint_bg_color = if light {
        egui::Color32::from_rgba_premultiplied(226, 232, 240, 255)
    } else {
        egui::Color32::from_rgba_premultiplied(24, 24, 24, 24)
    };
    visuals.extreme_bg_color = flyout_palette::INPUT();
    visuals.text_edit_bg_color = Some(flyout_palette::INPUT());
    visuals.code_bg_color = flyout_palette::INPUT();
    visuals.warn_fg_color = if light {
        egui::Color32::from_rgb(180, 83, 9)
    } else {
        egui::Color32::from_rgb(253, 186, 116)
    };
    visuals.error_fg_color = if light {
        egui::Color32::from_rgb(185, 28, 28)
    } else {
        egui::Color32::from_rgb(252, 165, 165)
    };
    visuals.window_fill = egui::Color32::TRANSPARENT;
    visuals.panel_fill = egui::Color32::TRANSPARENT;
    visuals.window_stroke = egui::Stroke::NONE;
    visuals.window_corner_radius = egui::CornerRadius::same(22);
    visuals.menu_corner_radius = egui::CornerRadius::same(16);
    visuals.selection.bg_fill = accent.gamma_multiply(if light { 0.28 } else { 0.42 });
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, accent);
    visuals.disabled_alpha = 0.55;

    let widget = |fill, weak_fill, stroke_color, expansion| egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: weak_fill,
        bg_stroke: egui::Stroke::new(1.0_f32, stroke_color),
        corner_radius: egui::CornerRadius::same(GLASS_BUTTON_RADIUS),
        fg_stroke: egui::Stroke::new(1.0_f32, flyout_palette::PRIMARY()),
        expansion,
    };
    let control_stroke = |alpha: u8| {
        if light {
            egui::Color32::from_rgba_unmultiplied(100, 110, 124, alpha)
        } else {
            egui::Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
        }
    };
    visuals.widgets.noninteractive = widget(
        flyout_palette::CARD(),
        egui::Color32::TRANSPARENT,
        flyout_palette::DIVIDER(),
        0.0,
    );
    visuals.widgets.inactive = widget(
        flyout_palette::CONTROL(),
        flyout_palette::CONTROL(),
        control_stroke(if light { 92 } else { 88 }),
        0.0,
    );
    visuals.widgets.hovered = widget(
        flyout_palette::CONTROL_HOVER(),
        flyout_palette::CONTROL_HOVER(),
        control_stroke(if light { 132 } else { 128 }),
        1.0,
    );
    visuals.widgets.active = widget(
        flyout_palette::CONTROL_ACTIVE(),
        flyout_palette::CONTROL_ACTIVE(),
        accent,
        1.0,
    );
    visuals.widgets.open = visuals.widgets.active;
}

/// Windows system fonts with complete Vietnamese coverage, in preference
/// order. egui's bundled default font lacks several Vietnamese combining /
/// precomposed glyphs, which showed as empty squares in Settings.
const VIETNAMESE_FONT_CANDIDATES: &[(&str, &str)] = &[
    ("Segoe UI", "segoeui.ttf"),
    ("Segoe UI Variable", "SegUIVar.ttf"),
    ("Arial", "arial.ttf"),
    ("Tahoma", "tahoma.ttf"),
];

fn windows_fonts_dir() -> PathBuf {
    env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

/// Load a Windows system font as egui's first proportional font so every
/// surface (taskbar widget, flyout, context menu and Settings, including
/// text inputs and search results) renders Vietnamese correctly. The
/// bundled egui fonts remain as fallback after it. If no candidate can be
/// read, keep the defaults and log that fact instead of failing startup.
fn install_vietnamese_fonts(ctx: &egui::Context, log_path: &Path) {
    let fonts_dir = windows_fonts_dir();
    let mut definitions = egui::FontDefinitions::default();
    let loaded: Option<&str> = Some("Lato");

    // Lato (embedded, SIL OFL 1.1, assets/OFL.txt) is the app font at
    // It covers Vietnamese. Windows fonts below stay as
    // fallback for any glyph Lato lacks.
    definitions.font_data.insert(
        "Lato".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Lato-Regular.ttf")).into(),
    );
    if let Some(family) = definitions
        .families
        .get_mut(&egui::FontFamily::Proportional)
    {
        family.insert(0, "Lato".to_owned());
    }

    for (name, file) in VIETNAMESE_FONT_CANDIDATES {
        let path = fonts_dir.join(file);
        match fs::read(&path) {
            Ok(bytes) if !bytes.is_empty() => {
                definitions
                    .font_data
                    .insert((*name).to_owned(), egui::FontData::from_owned(bytes).into());
                if let Some(family) = definitions
                    .families
                    .get_mut(&egui::FontFamily::Proportional)
                {
                    family.insert(1, (*name).to_owned());
                }
                break;
            }
            _ => continue,
        }
    }

    // Symbol fallback after the Vietnamese text font, for any remaining
    // symbols in labels/status text.
    if let Ok(bytes) = fs::read(fonts_dir.join("seguisym.ttf")) {
        if !bytes.is_empty() {
            definitions.font_data.insert(
                "Segoe UI Symbol".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            if let Some(family) = definitions
                .families
                .get_mut(&egui::FontFamily::Proportional)
            {
                family.push("Segoe UI Symbol".to_owned());
            }
        }
    }

    ctx.set_fonts(definitions);
    match loaded {
        Some(name) => append_log(
            log_path,
            &format!(
                "font: embedded Lato primary ({name}); Windows font fallback for Vietnamese text"
            ),
        ),
        None => append_log(
            log_path,
            "font: no Windows system font found; keeping egui default fonts",
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeatherIconKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunderstorm,
}

/// Map an Open-Meteo WMO weather code to a drawable icon. Older cache files
/// have no code, so fall back to the stored condition text.
fn weather_icon_kind(code: Option<u8>, condition: &str) -> WeatherIconKind {
    if let Some(code) = code {
        return match code {
            0 => WeatherIconKind::Clear,
            1 | 2 => WeatherIconKind::PartlyCloudy,
            3 => WeatherIconKind::Cloudy,
            45 | 48 => WeatherIconKind::Fog,
            51 | 53 | 55 | 56 | 57 => WeatherIconKind::Drizzle,
            61 | 63 | 65 | 66 | 67 | 80..=82 => WeatherIconKind::Rain,
            71 | 73 | 75 | 77 | 85 | 86 => WeatherIconKind::Snow,
            95 | 96 | 99 => WeatherIconKind::Thunderstorm,
            _ => WeatherIconKind::Cloudy,
        };
    }
    let condition = condition.to_ascii_lowercase();
    if condition.contains("thunder") {
        WeatherIconKind::Thunderstorm
    } else if condition.contains("snow") {
        WeatherIconKind::Snow
    } else if condition.contains("drizzle") {
        WeatherIconKind::Drizzle
    } else if condition.contains("rain") || condition.contains("shower") {
        WeatherIconKind::Rain
    } else if condition.contains("fog") {
        WeatherIconKind::Fog
    } else if condition.contains("partly") || condition.contains("mainly") {
        WeatherIconKind::PartlyCloudy
    } else if condition.contains("clear") {
        WeatherIconKind::Clear
    } else {
        WeatherIconKind::Cloudy
    }
}

fn uv_label(value: Option<f64>, language: &str) -> String {
    let Some(value) = value.filter(|value| value.is_finite()) else {
        return "--".into();
    };
    let level = if value < 3.0 {
        tr(language, "Thấp", "Low")
    } else if value < 6.0 {
        tr(language, "Trung bình", "Moderate")
    } else if value < 8.0 {
        tr(language, "Cao", "High")
    } else if value < 11.0 {
        tr(language, "Rất cao", "Very high")
    } else {
        tr(language, "Cực cao", "Extreme")
    };
    format!("{value:.0} {level}")
}

fn format_optional_temperature(value: Option<f64>, unit: &str) -> String {
    value
        .filter(|value| value.is_finite())
        .map(|value| format!("{value:.0}°{unit}"))
        .unwrap_or_else(|| "--".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HourlyStripItem {
    Hour(usize),
    Sunrise(chrono::NaiveDateTime),
}

/// Seven columns like the reference: the next hours, with the next sunrise
/// inserted in chronological order when it falls inside that window.
fn hourly_strip_items(
    hourly: &[weather::HourlyForecast],
    daily: &[weather::DailyForecast],
) -> Vec<HourlyStripItem> {
    let Some(first) = hourly.first() else {
        return Vec::new();
    };
    let sunrise = daily
        .iter()
        .filter_map(|day| day.sunrise)
        .find(|sunrise| *sunrise > first.time);
    let mut items = Vec::new();
    for (index, hour) in hourly.iter().enumerate() {
        if items.len() >= 7 {
            break;
        }
        if let Some(sunrise) = sunrise {
            if sunrise <= hour.time && !items.contains(&HourlyStripItem::Sunrise(sunrise)) {
                items.push(HourlyStripItem::Sunrise(sunrise));
                if items.len() >= 7 {
                    break;
                }
            }
        }
        items.push(HourlyStripItem::Hour(index));
    }
    items
}

/// Size of the board in points: as the user made it, but never larger than the
/// work area, else the usual one.
fn board_size(work_area: (f64, f64, f64, f64), chosen: Option<(f64, f64)>) -> (f64, f64) {
    let Some((width, height)) = chosen else {
        return flyout_size(work_area);
    };
    let fit = |wanted: f64, least: f64, room: f64| wanted.max(least).min(room).max(1.0);
    (
        fit(width, WINDOW_MIN_SIZE.0, work_area.2 - work_area.0),
        fit(height, WINDOW_MIN_SIZE.1, work_area.3 - work_area.1),
    )
}

/// Rounding of the board. A maximized one ends at the edges of the screen, where
/// round corners would let the desktop through.
fn board_radius(maximized: bool) -> f32 {
    const RADIUS: f32 = 22.0;
    if maximized {
        0.0
    } else {
        RADIUS
    }
}

/// Usual card size of the flyout: the reference proportions, shrunk to fit a
/// smaller work area (the columns scroll sideways and get shorter bars).
fn flyout_size(work_area: (f64, f64, f64, f64)) -> (f64, f64) {
    let work_width = (work_area.2 - work_area.0).max(0.0);
    let work_height = (work_area.3 - work_area.1).max(0.0);
    let width = (work_width - 16.0)
        .clamp(220.0, WINDOW_WIDTH as f64)
        .min(work_width);
    let height = (work_height - 16.0)
        .clamp(400.0, WINDOW_HEIGHT as f64)
        .min(work_height);
    (width.max(1.0), height.max(1.0))
}

fn draw_cloud_shape(painter: &egui::Painter, center: egui::Pos2, scale: f32, color: egui::Color32) {
    painter.circle_filled(center + egui::vec2(-11.0, 2.0) * scale, 9.0 * scale, color);
    painter.circle_filled(center + egui::vec2(0.0, -5.0) * scale, 12.0 * scale, color);
    painter.circle_filled(center + egui::vec2(12.0, 2.0) * scale, 8.0 * scale, color);
    let base = egui::Rect::from_center_size(
        center + egui::vec2(0.0, 5.0) * scale,
        egui::vec2(34.0, 12.0) * scale,
    );
    let radius = egui::CornerRadius::same((6.0 * scale).round().max(1.0) as u8);
    painter.rect_filled(base, radius, color);
    // A faint neutral outline separates overlapping white cloud puffs on
    // the smoked frost without drawing a dark cartoon edge.
    let outline = egui::Stroke::new((0.8 * scale).max(0.5), flyout_palette::CLOUD_OUTLINE());
    painter.circle_stroke(
        center + egui::vec2(-11.0, 2.0) * scale,
        9.0 * scale,
        outline,
    );
    painter.circle_stroke(
        center + egui::vec2(0.0, -5.0) * scale,
        12.0 * scale,
        outline,
    );
    painter.circle_stroke(center + egui::vec2(12.0, 2.0) * scale, 8.0 * scale, outline);
    painter.rect_stroke(base, radius, outline, egui::StrokeKind::Inside);
}

fn draw_sun_shape(painter: &egui::Painter, center: egui::Pos2, scale: f32) {
    let color = flyout_palette::SUN();
    for step in 0..8 {
        let angle = step as f32 * std::f32::consts::FRAC_PI_4;
        let direction = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [
                center + direction * 13.0 * scale,
                center + direction * 18.0 * scale,
            ],
            egui::Stroke::new((2.4 * scale).max(1.0), color),
        );
    }
    painter.circle_filled(center, 10.0 * scale, color);
}

fn draw_moon_shape(painter: &egui::Painter, center: egui::Pos2, scale: f32) {
    // A real crescent rather than a black disc over a white one, which
    // would show as a dark blot on glass.
    let color = flyout_palette::MOON();
    let (moon, cut) = (13.0_f32, 11.0_f32);
    let offset = egui::vec2(7.0, -4.0);
    let distance = offset.length();
    let axis = offset.angle();
    let moon_angle =
        ((distance * distance + moon * moon - cut * cut) / (2.0 * distance * moon)).acos();
    let cut_angle =
        ((distance * distance + cut * cut - moon * moon) / (2.0 * distance * cut)).acos();
    const STEPS: u32 = 28;
    let mut mesh = egui::Mesh::default();
    let (mut outer, mut inner) = (Vec::new(), Vec::new());
    for step in 0..=STEPS {
        let t = step as f32 / STEPS as f32;
        let outer_angle = axis + moon_angle + t * (std::f32::consts::TAU - 2.0 * moon_angle);
        let inner_angle = axis + std::f32::consts::PI - cut_angle + t * 2.0 * cut_angle;
        let outer_point = center + egui::Vec2::angled(outer_angle) * moon * scale;
        let inner_point = center + (offset + egui::Vec2::angled(inner_angle) * cut) * scale;
        mesh.colored_vertex(outer_point, color);
        mesh.colored_vertex(inner_point, color);
        if step > 0 {
            let base = step * 2;
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
        outer.push(outer_point);
        inner.push(inner_point);
    }
    painter.add(egui::Shape::mesh(mesh));
    // Thin outlines only to smooth the mesh edges. The two arcs stay
    // separate open lines: a closed outline would be mitred at the horns,
    // and egui extends such sharp corners into a long horizontal spike.
    for arc in [outer, inner] {
        painter.add(egui::Shape::line(arc, egui::Stroke::new(0.6_f32, color)));
    }
}

/// Vector weather icon drawn with egui shapes, so it never depends on an
/// emoji/symbol font being installed.
fn draw_weather_icon_at(
    painter: &egui::Painter,
    rect: egui::Rect,
    kind: WeatherIconKind,
    is_day: Option<bool>,
) {
    let size = rect.width().min(rect.height());
    let center = rect.center();
    let scale = size / 48.0;
    let day = is_day.unwrap_or(true);
    match kind {
        WeatherIconKind::Clear => {
            if day {
                draw_sun_shape(painter, center, scale * 1.15);
            } else {
                draw_moon_shape(painter, center, scale * 1.15);
            }
        }
        WeatherIconKind::PartlyCloudy => {
            if day {
                draw_sun_shape(
                    painter,
                    center + egui::vec2(-9.0, -9.0) * scale,
                    scale * 0.72,
                );
            } else {
                draw_moon_shape(
                    painter,
                    center + egui::vec2(-10.0, -9.0) * scale,
                    scale * 0.72,
                );
            }
            draw_cloud_shape(
                painter,
                center + egui::vec2(4.0, 7.0) * scale,
                scale * 0.92,
                flyout_palette::CLOUD(),
            );
        }
        WeatherIconKind::Cloudy => {
            draw_cloud_shape(
                painter,
                center + egui::vec2(-5.0, -7.0) * scale,
                scale * 0.8,
                flyout_palette::CLOUD_DARK(),
            );
            draw_cloud_shape(
                painter,
                center + egui::vec2(4.0, 6.0) * scale,
                scale,
                flyout_palette::CLOUD(),
            );
        }
        WeatherIconKind::Fog => {
            draw_cloud_shape(
                painter,
                center + egui::vec2(0.0, -8.0) * scale,
                scale * 0.92,
                flyout_palette::CLOUD(),
            );
            for (index, width) in [30.0, 24.0, 30.0].iter().enumerate() {
                let y = center.y + (10.0 + index as f32 * 6.0) * scale;
                painter.line_segment(
                    [
                        egui::pos2(center.x - width * 0.5 * scale, y),
                        egui::pos2(center.x + width * 0.5 * scale, y),
                    ],
                    egui::Stroke::new((2.2 * scale).max(1.0), flyout_palette::SECONDARY()),
                );
            }
        }
        WeatherIconKind::Drizzle | WeatherIconKind::Rain => {
            draw_cloud_shape(
                painter,
                center + egui::vec2(0.0, -8.0) * scale,
                scale,
                flyout_palette::CLOUD(),
            );
            let drops = if kind == WeatherIconKind::Drizzle {
                3
            } else {
                4
            };
            for index in 0..drops {
                let x = center.x + (-13.5 + index as f32 * 9.0) * scale;
                let y = center.y + 10.0 * scale;
                painter.line_segment(
                    [
                        egui::pos2(x + 2.0 * scale, y),
                        egui::pos2(x - 2.0 * scale, y + 9.0 * scale),
                    ],
                    egui::Stroke::new((2.4 * scale).max(1.0), flyout_palette::RAIN()),
                );
            }
        }
        WeatherIconKind::Snow => {
            draw_cloud_shape(
                painter,
                center + egui::vec2(0.0, -8.0) * scale,
                scale,
                flyout_palette::CLOUD(),
            );
            for index in 0..3 {
                let flake = center + egui::vec2(-12.0 + index as f32 * 12.0, 14.0) * scale;
                for step in 0..3 {
                    let angle = step as f32 * std::f32::consts::FRAC_PI_3;
                    let direction = egui::vec2(angle.cos(), angle.sin());
                    painter.line_segment(
                        [
                            flake - direction * 4.5 * scale,
                            flake + direction * 4.5 * scale,
                        ],
                        egui::Stroke::new((1.8 * scale).max(1.0), flyout_palette::SECONDARY()),
                    );
                }
            }
        }
        WeatherIconKind::Thunderstorm => {
            draw_cloud_shape(
                painter,
                center + egui::vec2(0.0, -9.0) * scale,
                scale,
                flyout_palette::CLOUD_DARK(),
            );
            let bolt = vec![
                center + egui::vec2(3.0, 2.0) * scale,
                center + egui::vec2(-6.0, 15.0) * scale,
                center + egui::vec2(0.0, 15.0) * scale,
                center + egui::vec2(-3.0, 24.0) * scale,
                center + egui::vec2(9.0, 10.0) * scale,
                center + egui::vec2(2.0, 10.0) * scale,
            ];
            painter.add(egui::Shape::convex_polygon(
                bolt,
                flyout_palette::SUN(),
                egui::Stroke::NONE,
            ));
        }
    }
}

fn draw_sunrise_icon(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center() + egui::vec2(0.0, 4.0);
    let scale = size / 48.0;
    for step in 0..5 {
        let angle = std::f32::consts::PI + step as f32 * std::f32::consts::FRAC_PI_4;
        let direction = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [
                center + direction * 15.0 * scale,
                center + direction * 20.0 * scale,
            ],
            egui::Stroke::new((2.2 * scale).max(1.0), flyout_palette::SUN()),
        );
    }
    painter.circle_filled(center, 11.0 * scale, flyout_palette::SUN());
    painter.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect.left(), center.y),
            egui::pos2(rect.right(), rect.bottom()),
        ),
        egui::CornerRadius::ZERO,
        flyout_palette::CARD(),
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + 3.0, center.y + 2.0),
            egui::pos2(rect.right() - 3.0, center.y + 2.0),
        ],
        egui::Stroke::new(2.0_f32, flyout_palette::SECONDARY()),
    );
    // Up arrow above the horizon.
    let tip = egui::pos2(center.x, rect.top() + 3.0);
    painter.line_segment(
        [tip, egui::pos2(center.x, center.y - 13.0 * scale)],
        egui::Stroke::new(2.0_f32, flyout_palette::SECONDARY()),
    );
    painter.line_segment(
        [tip, tip + egui::vec2(-4.0, 5.0)],
        egui::Stroke::new(2.0_f32, flyout_palette::SECONDARY()),
    );
    painter.line_segment(
        [tip, tip + egui::vec2(4.0, 5.0)],
        egui::Stroke::new(2.0_f32, flyout_palette::SECONDARY()),
    );
}

#[derive(Debug)]
enum AppCommand {
    /// Left click on the tray icon.
    TrayClick,
    /// The left button was held on the tray icon.
    TrayHold,
    /// Esc while the popup of a long press shows.
    TrayHoldEscape,
    /// Right click on the tray icon.
    TrayMenu,
    Refresh,
    OpenSettings,
    OpenAbout,
    /// Chosen in the tray menu: shows About, which has the result.
    CheckUpdates,
    /// A button of the update area in About.
    Update(UpdateAction),
    /// Chosen in the city dropdown.
    SelectCity(SavedCity),
    CloseCityMenu,
}

/// True while the weather window, menu, hourly popup or Settings is open.
static SURFACE_OPEN: AtomicBool = AtomicBool::new(false);

/// eframe may stop calling `App::update` while the root window is hidden.
/// This small background thread wakes egui explicitly so scheduled refreshes
/// and settings reloads run while only the tray icon is shown: four times a
/// second with a window open (click-outside handling), once a second idle.
/// Tray commands wake the app themselves.
fn spawn_wake_pump(ctx: egui::Context) {
    std::thread::spawn(move || {
        for tick in 0u64.. {
            std::thread::sleep(Duration::from_millis(250));
            if SURFACE_OPEN.load(Ordering::SeqCst) || tick % 4 == 0 {
                ctx.request_repaint();
                wake_app_window();
            }
        }
    });
}

fn find_window_by_title(title: &'static str) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId},
    };

    struct Search {
        pid: u32,
        title: &'static str,
        hwnd: HWND,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = &mut *(lparam as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != search.pid {
            return 1;
        }

        let mut buffer = [0u16; 128];
        let length = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        if length > 0 {
            let title = String::from_utf16_lossy(&buffer[..length as usize]);
            if title == search.title {
                search.hwnd = hwnd;
                return 0;
            }
        }
        1
    }

    let mut search = Search {
        pid: std::process::id(),
        title,
        hwnd: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(callback), &mut search as *mut Search as LPARAM);
    }
    (!search.hwnd.is_null()).then_some(search.hwnd)
}

fn find_app_window() -> Option<windows_sys::Win32::Foundation::HWND> {
    find_window_by_title(WINDOW_TITLE)
}

/// What a left click on the tray icon should do to the weather window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayClickAction {
    /// Closed or minimized: show it.
    Open,
    /// Open but another app is in front: bring it back without closing it.
    Raise,
    /// Already in front: toggle it closed.
    Close,
}

fn tray_click_action(main_on_screen: bool, weather_foreground: bool) -> TrayClickAction {
    if !main_on_screen {
        TrayClickAction::Open
    } else if weather_foreground {
        TrayClickAction::Close
    } else {
        TrayClickAction::Raise
    }
}

/// Whether a persistent WeatherWidget window was the last real foreground
/// window. This cannot be read at tray-click time: clicking the tray icon
/// makes `Shell_TrayWnd` foreground before the callback arrives, and the
/// tray thread then foregrounds its own hidden window so the next window can
/// take focus. The tray thread therefore notes the foreground on a timer,
/// ignoring the taskbar and WeatherWidget's temporary surfaces.
static WEATHER_FOREGROUND: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ForegroundNote {
    Weather,
    Other,
    Ignore,
}

fn foreground_note(own_process: bool, title: &str, class: &str) -> ForegroundNote {
    if own_process {
        // The hover popup, context menu, city dropdown, backdrops and the
        // hidden tray window must not overwrite the state of the persistent
        // weather/About windows behind them.
        if title == WINDOW_TITLE || title == ABOUT_TITLE {
            ForegroundNote::Weather
        } else {
            ForegroundNote::Ignore
        }
    } else if matches!(
        class,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            // The hidden-icons flyout: Windows 10, then Windows 11.
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    ) {
        // Clicking the tray/taskbar itself is not switching to another app.
        ForegroundNote::Ignore
    } else {
        ForegroundNote::Other
    }
}

fn current_foreground_note() -> ForegroundNote {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_null() {
        return ForegroundNote::Ignore;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(foreground, &mut pid);
    }
    let mut title = [0u16; 128];
    let title_len = unsafe { GetWindowTextW(foreground, title.as_mut_ptr(), title.len() as i32) };
    let title = if title_len > 0 {
        String::from_utf16_lossy(&title[..title_len as usize])
    } else {
        String::new()
    };
    let mut class = [0u16; 128];
    let class_len = unsafe { GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32) };
    let class = if class_len > 0 {
        String::from_utf16_lossy(&class[..class_len as usize])
    } else {
        String::new()
    };
    foreground_note(pid == std::process::id(), &title, &class)
}

fn note_foreground_window() {
    match current_foreground_note() {
        ForegroundNote::Weather => WEATHER_FOREGROUND.store(true, Ordering::SeqCst),
        ForegroundNote::Other => WEATHER_FOREGROUND.store(false, Ordering::SeqCst),
        ForegroundNote::Ignore => {}
    }
}

fn weather_window_is_foreground() -> bool {
    WEATHER_FOREGROUND.load(Ordering::SeqCst)
}

fn is_no_activate(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE,
    };

    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE as isize != 0 }
}

/// Make a popup a no-activate window with a transparent background, so
/// showing it never takes focus from the app the user is working in.
fn ensure_no_activate(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::{
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE},
            Gdi::{
                GetStockObject, RedrawWindow, BLACK_BRUSH, RDW_ALLCHILDREN, RDW_ERASE,
                RDW_INVALIDATE, RDW_UPDATENOW,
            },
        },
        UI::WindowsAndMessaging::{
            GetClassLongPtrW, GetWindowLongPtrW, SetClassLongPtrW, SetWindowLongPtrW,
            GCLP_HBRBACKGROUND, GWL_EXSTYLE, WS_EX_NOACTIVATE,
        },
    };

    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ex_style & WS_EX_NOACTIVATE as isize == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | WS_EX_NOACTIVATE as isize);
        }

        // DirectComposition presents the wgpu swapchain above the window's
        // GDI redirection surface. eframe/winit cannot create this deferred
        // viewport with WS_EX_NOREDIRECTIONBITMAP, so that surface would
        // otherwise remain as an opaque white rectangle underneath the
        // premultiplied-alpha swapchain. winit enables DWM blur-behind with
        // an empty region for transparent windows; with that composition
        // mode, a black class background is treated as transparent. This
        // is the missing half of the DComp fix: DComp alone changes the
        // black box to a white box.
        let black_brush = GetStockObject(BLACK_BRUSH) as isize;
        if GetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND) != black_brush as usize {
            SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, black_brush);
        }

        // The card paints its own rounded glass edge, so DWM
        // must not add a border or a second corner clip.
        let border_color = 0xFFFF_FFFEu32; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &border_color as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let corner_preference = 1u32; // DWMWCP_DONOTROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner_preference as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        // Erase the white fill the redirection surface may still hold from
        // creation; changing the brush alone does not repaint it.
        RedrawWindow(
            hwnd,
            std::ptr::null(),
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
    }
}

struct GlassNativeState {
    prepared_hwnd: AtomicUsize,
    prepared_size: AtomicU64,
    /// 0 = not applied yet, 1 = dark, 2 = light. A theme change must
    /// reapply the native immersive mode even when size/HWND are unchanged.
    prepared_light: AtomicU32,
}

impl GlassNativeState {
    const fn new() -> Self {
        Self {
            prepared_hwnd: AtomicUsize::new(0),
            prepared_size: AtomicU64::new(0),
            prepared_light: AtomicU32::new(0),
        }
    }
}

static FLYOUT_GLASS_NATIVE: GlassNativeState = GlassNativeState::new();
static CONTEXT_MENU_GLASS_NATIVE: GlassNativeState = GlassNativeState::new();
static HOURLY_POPUP_GLASS_NATIVE: GlassNativeState = GlassNativeState::new();
static CITY_MENU_GLASS_NATIVE: GlassNativeState = GlassNativeState::new();
static ABOUT_GLASS_NATIVE: GlassNativeState = GlassNativeState::new();

// ---------------------------------------------------------------------------
// Real frosted backdrop: Windows.UI.Composition HostBackdropBrush
//
// eframe/wgpu owns the foreground swapchain of each glass window, and there
// is no composition layer behind that swapchain inside the same HWND. The
// documented way to get genuinely blurred pixels behind a Win32 window is a
// HostBackdropBrush: DWM samples what is behind the window and the brush is
// already blurred, so text/code behind the card becomes soft colour instead
// of readable detail. To keep that blur shaped like the rounded card (and
// behind, not over, the egui text), each glass surface gets a dedicated
// click-through backdrop HWND placed immediately below the egui window. The
// backdrop window carries only a SpriteVisual filled with the host backdrop
// brush and clipped to the card's rounded rectangle; the egui window above
// it paints a light smoked tint, bright rim and the crisp white content.
//
// All composition objects live on one dedicated thread with its own
// DispatcherQueue, as Windows.UI.Composition requires. The UI thread only
// says which surfaces are open; the backdrop thread follows each target's
// rectangle and z-order and touches a window only when something changed.
// A card is painted translucent only while its blur is confirmed in place
// (GLASS_ACTIVE_SINCE). Any failure is logged and leaves the opaque card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GlassSurface {
    Flyout = 0,
    ContextMenu = 1,
    Hourly = 2,
    Cities = 3,
    About = 4,
}

impl GlassSurface {
    const ALL: [Self; GLASS_SURFACES] = [
        Self::Flyout,
        Self::ContextMenu,
        Self::Hourly,
        Self::Cities,
        Self::About,
    ];

    fn from_title(title: &str) -> Option<Self> {
        match title {
            WINDOW_TITLE => Some(Self::Flyout),
            CONTEXT_MENU_TITLE => Some(Self::ContextMenu),
            HOURLY_POPUP_TITLE => Some(Self::Hourly),
            CITY_MENU_TITLE => Some(Self::Cities),
            ABOUT_TITLE => Some(Self::About),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Flyout => "flyout",
            Self::ContextMenu => "context menu",
            Self::Hourly => "hourly popup",
            Self::Cities => "city menu",
            Self::About => "about",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BackdropCommand {
    surface: GlassSurface,
    visible: bool,
    target_hwnd: usize,
    inset_px: [i32; 2],
    radius_px: f32,
}

const GLASS_SURFACES: usize = 5;
const GLASS_FADE_MS: f32 = 140.0;
const HOST_BACKDROP_WAKE_MESSAGE: u32 = 0x8000 + 0x47; // WM_APP + 0x47
/// How often the backdrop thread compares a visible backdrop with its
/// target. Comparing is read-only; windows are touched only on a change.
const HOST_BACKDROP_TRACK_MS: u32 = 15;
/// Consecutive failed attempts to sit directly below the target before the
/// surface gives up on glass and returns to the opaque card.
const HOST_BACKDROP_MAX_Z_FAILURES: u32 = 20;

/// `monotonic_ms` at which each surface's blur was confirmed in place below
/// its egui window, or 0 while it is not. This alone decides whether a card
/// may be painted translucent, so every failure path ends in the opaque card.
static GLASS_ACTIVE_SINCE: [AtomicU64; GLASS_SURFACES] =
    [const { AtomicU64::new(0) }; GLASS_SURFACES];
/// Number of native reposition/z-order calls, to verify that an idle surface
/// causes none.
static HOST_BACKDROP_PLACEMENTS: AtomicU64 = AtomicU64::new(0);
static HOST_BACKDROP_SENDER: std::sync::OnceLock<Mutex<Sender<BackdropCommand>>> =
    std::sync::OnceLock::new();
static HOST_BACKDROP_THREAD_ID: AtomicU64 = AtomicU64::new(0);
static HOST_BACKDROP_LAST: Mutex<[Option<BackdropCommand>; GLASS_SURFACES]> =
    Mutex::new([None; GLASS_SURFACES]);
static HOST_BACKDROP_LOG_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static HOST_BACKDROP_CONTEXT: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

fn host_backdrop_log(message: &str) {
    if let Some(path) = HOST_BACKDROP_LOG_PATH.get() {
        append_log(path, message);
    }
}

/// 0.0 = opaque card (no confirmed blur behind it), 1.0 = full glass tint.
/// Fades in once the blur is confirmed; drops to opaque immediately.
fn glass_level(ctx: &egui::Context, surface: GlassSurface) -> f32 {
    let since = GLASS_ACTIVE_SINCE[surface as usize].load(Ordering::SeqCst);
    let level = glass_fade(since, monotonic_ms());
    if level > 0.0 && level < 1.0 || since != 0 && level == 0.0 {
        ctx.request_repaint();
    }
    level
}

fn glass_fade(active_since: u64, now: u64) -> f32 {
    if active_since == 0 {
        0.0
    } else {
        (now.saturating_sub(active_since) as f32 / GLASS_FADE_MS).clamp(0.0, 1.0)
    }
}

fn set_glass_active(surface: GlassSurface, active: bool) {
    let slot = &GLASS_ACTIVE_SINCE[surface as usize];
    if (slot.load(Ordering::SeqCst) != 0) == active {
        return;
    }
    slot.store(
        if active { monotonic_ms().max(1) } else { 0 },
        Ordering::SeqCst,
    );
    if let Some(ctx) = HOST_BACKDROP_CONTEXT.get() {
        note_glass_change(ctx, surface);
    }
}

/// Surfaces, by `GlassSurface` bit, whose blur came or went since the last
/// root frame.
static GLASS_CHANGED: AtomicU32 = AtomicU32::new(0);

/// Called on the backdrop thread, when a popup may just have been removed.
/// Naming a removed viewport to egui brings it back without its settings,
/// and if another window than the root finishes its frame next, eframe opens
/// a real, empty "egui window" for it. So only the root is woken here;
/// `repaint_changed_glass` passes it on.
fn note_glass_change(ctx: &egui::Context, surface: GlassSurface) {
    GLASS_CHANGED.fetch_or(1 << surface as u32, Ordering::SeqCst);
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

/// Must run inside the root frame: viewports it does not show are dropped at
/// its end.
fn repaint_changed_glass(ctx: &egui::Context) {
    let changed = GLASS_CHANGED.swap(0, Ordering::SeqCst);
    for surface in GlassSurface::ALL {
        if changed & (1 << surface as u32) != 0 {
            ctx.request_repaint_of(match surface {
                GlassSurface::Flyout => egui::ViewportId::ROOT,
                GlassSurface::ContextMenu => context_menu_viewport_id(),
                GlassSurface::Hourly => hourly_popup_viewport_id(),
                GlassSurface::Cities => city_menu_viewport_id(),
                GlassSurface::About => about_viewport_id(),
            });
        }
    }
}

/// Tell the backdrop thread the wanted state of one surface, starting the
/// thread on first use. Unchanged states are dropped: position, size,
/// visibility and z-order are followed by the backdrop thread itself, so
/// nothing has to be re-sent per frame.
fn send_backdrop_command(command: BackdropCommand) {
    {
        let mut last = HOST_BACKDROP_LAST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let slot = &mut last[command.surface as usize];
        if *slot == Some(command) || (slot.is_none() && !command.visible) {
            return;
        }
        *slot = Some(command);
    }
    let sender = HOST_BACKDROP_SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<BackdropCommand>();
        std::thread::spawn(move || host_backdrop_thread(rx));
        Mutex::new(tx)
    });
    let sent = sender
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .send(command)
        .is_ok();
    let thread_id = HOST_BACKDROP_THREAD_ID.load(Ordering::SeqCst);
    if sent && thread_id != 0 {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                thread_id as u32,
                HOST_BACKDROP_WAKE_MESSAGE,
                0,
                0,
            );
        }
    }
}

/// Request blur behind one glass window. `inset_points`/`radius_points`
/// describe the painted card inside the window, matching the rectangle given
/// to `paint_liquid_glass`. Only the surface's own viewport may call this,
/// because only it knows its real pixels-per-point.
fn show_glass_backdrop(
    surface: GlassSurface,
    target: windows_sys::Win32::Foundation::HWND,
    pixels_per_point: f32,
    inset_points: [f32; 2],
    radius_points: f32,
) {
    let ppp = pixels_per_point.max(0.5);
    // One pixel inside the painted card, so no blur peeks past its rim.
    send_backdrop_command(BackdropCommand {
        surface,
        visible: true,
        target_hwnd: target as usize,
        inset_px: inset_points.map(|inset| (inset * ppp).round() as i32 + 1),
        radius_px: (radius_points * ppp - 1.0).max(0.0),
    });
}

fn hide_glass_backdrop(surface: GlassSurface) {
    send_backdrop_command(BackdropCommand {
        surface,
        visible: false,
        target_hwnd: 0,
        inset_px: [0, 0],
        radius_px: 0.0,
    });
}

struct BackdropWindow {
    hwnd: windows_sys::Win32::Foundation::HWND,
    // Kept alive for the life of the window; dropping either would remove
    // the blurred visual.
    _target: windows::UI::Composition::Desktop::DesktopWindowTarget,
    root: windows::UI::Composition::ContainerVisual,
    layers: [windows::UI::Composition::SpriteVisual; 2],
    geometry: windows::UI::Composition::CompositionRoundedRectangleGeometry,
}

unsafe extern "system" fn backdrop_window_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, message, wparam, lparam)
}

fn create_backdrop_window(
    compositor: &windows::UI::Composition::Compositor,
    surface: GlassSurface,
) -> Result<BackdropWindow, String> {
    use windows::core::Interface;
    use windows::Foundation::Numerics::Vector2;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, RegisterClassW, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    // WS_EX_NOREDIRECTIONBITMAP: the window has no GDI redirection surface;
    // its pixels come only from the composition visual. Combined with
    // WS_EX_TRANSPARENT + WS_EX_NOACTIVATE it never takes clicks or focus.
    const WS_EX_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;
    const DWMWA_USE_HOSTBACKDROPBRUSH: u32 = 17;
    const DWMWCP_DONOTROUND: i32 = 1;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

    let class_name: Vec<u16> = "WeatherWidgetGlassBackdrop\0".encode_utf16().collect();
    let title: Vec<u16> = format!("WeatherWidget {} backdrop\0", surface.label())
        .encode_utf16()
        .collect();
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(backdrop_window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // Registering the same class once per surface fails with
        // ERROR_CLASS_ALREADY_EXISTS, which is fine.
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(format!(
                "CreateWindowExW failed for {} backdrop",
                surface.label()
            ));
        }
        let use_host_backdrop: i32 = 1;
        let host_backdrop_result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &use_host_backdrop as *const i32 as *const std::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        if host_backdrop_result < 0 {
            return Err(format!(
                "DWMWA_USE_HOSTBACKDROPBRUSH rejected: 0x{host_backdrop_result:08X}"
            ));
        }
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &DWMWA_COLOR_NONE as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &DWMWCP_DONOTROUND as *const i32 as *const std::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );

        let interop = compositor
            .cast::<windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop>()
            .map_err(|error| format!("ICompositorDesktopInterop cast failed: {error}"))?;
        let target = interop
            .CreateDesktopWindowTarget(
                windows::Win32::Foundation::HWND(hwnd as *mut std::ffi::c_void),
                false,
            )
            .map_err(|error| format!("CreateDesktopWindowTarget failed: {error}"))?;
        let brush = compositor
            .CreateHostBackdropBrush()
            .map_err(|error| format!("CreateHostBackdropBrush failed: {error}"))?;
        // An opaque dark layer sits below the blur. If Windows stops
        // supplying backdrop pixels (battery saver, remote session), the
        // card turns dark instead of showing sharp windows through it.
        let solid = compositor
            .CreateColorBrushWithColor(windows::UI::Color {
                A: 255,
                R: 10,
                G: 10,
                B: 10,
            })
            .map_err(|error| format!("CreateColorBrush failed: {error}"))?;
        let sprite = || {
            compositor
                .CreateSpriteVisual()
                .map_err(|error| format!("CreateSpriteVisual failed: {error}"))
        };
        let layers = [sprite()?, sprite()?];
        layers[0]
            .SetBrush(&solid)
            .map_err(|error| format!("solid SetBrush failed: {error}"))?;
        layers[1]
            .SetBrush(&brush)
            .map_err(|error| format!("backdrop SetBrush failed: {error}"))?;
        let root = compositor
            .CreateContainerVisual()
            .map_err(|error| format!("CreateContainerVisual failed: {error}"))?;
        let children = root
            .Children()
            .map_err(|error| format!("ContainerVisual Children failed: {error}"))?;
        for layer in &layers {
            children
                .InsertAtTop(layer)
                .map_err(|error| format!("InsertAtTop failed: {error}"))?;
        }
        let geometry = compositor
            .CreateRoundedRectangleGeometry()
            .map_err(|error| format!("CreateRoundedRectangleGeometry failed: {error}"))?;
        geometry
            .SetOffset(Vector2 { X: 0.0, Y: 0.0 })
            .map_err(|error| format!("geometry SetOffset failed: {error}"))?;
        let clip = compositor
            .CreateGeometricClipWithGeometry(&geometry)
            .map_err(|error| format!("CreateGeometricClipWithGeometry failed: {error}"))?;
        root.SetClip(&clip)
            .map_err(|error| format!("ContainerVisual SetClip failed: {error}"))?;
        target
            .SetRoot(&root)
            .map_err(|error| format!("DesktopWindowTarget SetRoot failed: {error}"))?;
        let _: HWND = hwnd;
        Ok(BackdropWindow {
            hwnd,
            _target: target,
            root,
            layers,
            geometry,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BackdropPlacement {
    target_hwnd: usize,
    rect: [i32; 4],
    inset_px: [i32; 2],
    radius_px: f32,
}

#[derive(Default)]
struct BackdropState {
    wanted: Option<BackdropCommand>,
    window: Option<BackdropWindow>,
    shown: Option<BackdropPlacement>,
    /// Opacity last given to the blur visual.
    z_failures: u32,
    failed: bool,
}

/// Physical screen rectangle of a window's client area, or None when the
/// window is gone, hidden, minimized or parked as the 1x1 off-screen host.
fn glass_target_rect(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<[i32; 4]> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, IsIconic, IsWindow, IsWindowVisible,
    };

    unsafe {
        if hwnd.is_null()
            || IsWindow(hwnd) == 0
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
        {
            return None;
        }
        let mut client: RECT = std::mem::zeroed();
        let mut origin = POINT { x: 0, y: 0 };
        if GetClientRect(hwnd, &mut client) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        let card = MAIN_CARD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .filter(|(window, _)| *window == hwnd as usize)
            .map_or([client.right, client.bottom], |(_, card)| card);
        let size = [card[0].min(client.right), card[1].min(client.bottom)];
        (size[0] >= 48 && size[1] >= 48).then_some([
            origin.x,
            origin.y,
            origin.x + size[0],
            origin.y + size[1],
        ])
    }
}

/// True when no visible window overlapping `rect` lies between the target
/// and its backdrop.
fn backdrop_is_glued(
    target: windows_sys::Win32::Foundation::HWND,
    backdrop: windows_sys::Win32::Foundation::HWND,
    rect: [i32; 4],
) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowRect, IsWindowVisible, GW_HWNDNEXT,
    };

    let mut current = target;
    for _ in 0..256 {
        current = unsafe { GetWindow(current, GW_HWNDNEXT) };
        if current == backdrop {
            return true;
        }
        if current.is_null() {
            return false;
        }
        if unsafe { IsWindowVisible(current) } == 0 {
            continue;
        }
        let mut other: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(current, &mut other) } != 0
            && other.left < rect[2]
            && other.right > rect[0]
            && other.top < rect[3]
            && other.bottom > rect[1]
        {
            return false;
        }
    }
    false
}

fn window_is_topmost(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TOPMOST,
    };
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize != 0 }
}

/// Blur window of the weather window, or 0 before it exists.
static FLYOUT_BACKDROP_HWND: AtomicUsize = AtomicUsize::new(0);
/// Where the user last dropped the weather window, in physical pixels, and
/// whether its size changed; taken by `App::update`.
static MAIN_DROPPED_AT: Mutex<Option<([i32; 4], bool)>> = Mutex::new(None);
/// The user is moving or sizing the weather window right now.
static MAIN_IN_HAND: AtomicBool = AtomicBool::new(false);
/// The edges of the weather window can be dragged: it is open, not maximized
/// and stands still.
static MAIN_SIZABLE: AtomicBool = AtomicBool::new(false);
/// New rectangle for `MAIN_PLACE_MESSAGE` and the size of the board in it, in
/// physical pixels.
static MAIN_PLACE: Mutex<Option<([i32; 4], [i32; 2])>> = Mutex::new(None);
/// The weather window and the size of the board in its upper left corner, while
/// a transition gives the window more room than the board takes.
static MAIN_CARD: Mutex<Option<(usize, [i32; 2])>> = Mutex::new(None);
const MAIN_PLACE_MESSAGE: u32 = 0x8000 + 0x48; // WM_APP + 0x48

/// Move and size the weather window in one step. The window does it in answer
/// to a message instead of inside a frame of the app: it can then paint the new
/// size at once, as it does while an edge is dragged, and the old picture is
/// not seen at the new place. A mere move follows right after the frame that
/// asked for it was presented.
fn put_main_window_at(rect: [i32; 4], card: [i32; 2]) {
    if let Some(hwnd) = find_app_window() {
        *MAIN_PLACE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((rect, card));
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                MAIN_PLACE_MESSAGE,
                0,
                0,
            );
        }
    }
}

/// The edge or corner of a window of `size` at a point in it, as a hit-test
/// code of Windows. The corners reach further, to the rounding of the board.
fn edge_grip(size: (i32, i32), point: (i32, i32), scale: f64) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    };

    let side = |at: i32, length: i32, reach: f64| {
        let reach = (reach * scale).round() as i32;
        i32::from(at >= length - reach) - i32::from(at < reach)
    };
    let sides = |reach| (side(point.0, size.0, reach), side(point.1, size.1, reach));
    let (corner, edge) = (sides(14.0), sides(6.0));
    let (x, y) = if corner.0 != 0 && corner.1 != 0 {
        corner
    } else {
        edge
    };
    match (x, y) {
        (-1, -1) => Some(HTTOPLEFT),
        (1, -1) => Some(HTTOPRIGHT),
        (-1, 1) => Some(HTBOTTOMLEFT),
        (1, 1) => Some(HTBOTTOMRIGHT),
        (-1, _) => Some(HTLEFT),
        (1, _) => Some(HTRIGHT),
        (_, -1) => Some(HTTOP),
        (_, 1) => Some(HTBOTTOM),
        _ => None,
    }
}

/// Limit a rectangle whose `side` (a WMSZ code) is being dragged: it stays in
/// the work area and at least as large as `least`, and the opposite side does
/// not move.
fn sized_rect(rect: [i32; 4], side: u32, area: [i32; 4], least: (i32, i32)) -> [i32; 4] {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP,
        WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
    };

    let [mut left, mut top, mut right, mut bottom] = rect;
    if matches!(side, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        left = left.max(area[0]).min(right - least.0);
    }
    if matches!(side, WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT) {
        right = right.min(area[2]).max(left + least.0);
    }
    if matches!(side, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        top = top.max(area[1]).min(bottom - least.1);
    }
    if matches!(side, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT) {
        bottom = bottom.min(area[3]).max(top + least.1);
    }
    [left, top, right, bottom]
}

/// Keep a window of `size` completely inside `area`; one larger than the
/// area starts at its top left.
fn clamp_to_area(area: PhysicalRect, position: (f64, f64), size: (f64, f64)) -> (f64, f64) {
    (
        position.0.min(area.2 - size.0).max(area.0),
        position.1.min(area.3 - size.1).max(area.1),
    )
}

/// A click or a key press waits for the thread of the main window.
fn input_is_waiting() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetQueueStatus, QS_KEY, QS_MOUSEBUTTON};
    let wanted = QS_KEY | QS_MOUSEBUTTON;
    unsafe { (GetQueueStatus(wanted) >> 16) & wanted != 0 }
}

/// Pointer position in client coordinates, packed for a mouse message.
fn lparam_of_cursor(hwnd: windows_sys::Win32::Foundation::HWND) -> isize {
    let (x, y) = cursor_position().unwrap_or_default();
    let mut point = windows_sys::Win32::Foundation::POINT { x, y };
    unsafe {
        windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point);
    }
    (point.x as u16 as u32 | (point.y as u16 as u32) << 16) as isize
}

/// Put the blur of the weather window behind its board.
unsafe fn move_blur_along(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindowVisible, SetWindowPos, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
        SWP_NOZORDER,
    };
    let backdrop =
        FLYOUT_BACKDROP_HWND.load(Ordering::SeqCst) as windows_sys::Win32::Foundation::HWND;
    // The blur of a closed board is hidden, and must stay so.
    if backdrop.is_null() || IsWindowVisible(backdrop) == 0 {
        return;
    }
    if let Some([left, top, right, bottom]) = glass_target_rect(hwnd) {
        // Asynchronous: the blur belongs to another thread, and waiting for it
        // here could stall the drag. Its window cuts off what is too large until
        // that thread fits the shape.
        SetWindowPos(
            backdrop,
            std::ptr::null_mut(),
            left,
            top,
            right - left,
            bottom - top,
            SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER,
        );
    }
}

/// Runs inside the weather window's own message handling. While the user moves
/// it or drags one of its edges, this keeps it in the work area and not too
/// small, changes its blur in the same step instead of at the next tracking
/// tick, and reports where it was dropped.
unsafe extern "system" fn main_drag_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    _id: usize,
    _data: usize,
) -> isize {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::{
        Shell::DefSubclassProc,
        WindowsAndMessaging::{
            GetWindowLongPtrW, GetWindowRect, LoadCursorW, PostMessageW, SetCursor,
            SetWindowLongPtrW, SetWindowPos, GWL_STYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
            HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_SIZENESW, IDC_SIZENS,
            IDC_SIZENWSE, IDC_SIZEWE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
            SWP_NOZORDER, WINDOWPOS, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_LBUTTONUP, WM_MOVING,
            WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_SETCURSOR, WM_SIZING, WM_WINDOWPOSCHANGED,
            WS_THICKFRAME,
        },
    };

    /// Where the running drag started.
    static STARTED_AT: Mutex<Option<[i32; 4]>> = Mutex::new(None);
    let started_at = || {
        STARTED_AT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let place = || {
        let mut rect: RECT = std::mem::zeroed();
        (GetWindowRect(hwnd, &mut rect) != 0).then_some([
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
        ])
    };
    let scale = || windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as f64 / 96.0;

    match message {
        MAIN_PLACE_MESSAGE => {
            let rect = MAIN_PLACE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(([left, top, right, bottom], card)) = rect {
                let size = [right - left, bottom - top];
                let old = place();
                let before = old.map(|rect| [rect[2] - rect[0], rect[3] - rect[1]]);
                let gliding = card != size;
                *MAIN_CARD
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    gliding.then_some((hwnd as usize, card));
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    left,
                    top,
                    right - left,
                    bottom - top,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER,
                );
                if old == Some([left, top, right, bottom]) {
                    // Windows tells nothing about a window that stays, but the
                    // board in it may have another size.
                    move_blur_along(hwnd);
                }
                if gliding && before == Some(size) {
                    // The next step starts with the next picture of the screen,
                    // so that nothing painted for it waits in a queue while the
                    // window has already moved.
                    windows_sys::Win32::Graphics::Dwm::DwmFlush();
                }
            }
            return 0;
        }
        WM_NCHITTEST if MAIN_SIZABLE.load(Ordering::SeqCst) => {
            let point = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
            let grip = glass_target_rect(hwnd).and_then(|[left, top, right, bottom]| {
                edge_grip(
                    (right - left, bottom - top),
                    (point.0 - left, point.1 - top),
                    scale(),
                )
            });
            if let Some(grip) = grip {
                return grip as isize;
            }
        }
        WM_SETCURSOR => {
            let cursor = match lparam as u16 as u32 {
                HTLEFT | HTRIGHT => IDC_SIZEWE,
                HTTOP | HTBOTTOM => IDC_SIZENS,
                HTTOPLEFT | HTBOTTOMRIGHT => IDC_SIZENWSE,
                HTTOPRIGHT | HTBOTTOMLEFT => IDC_SIZENESW,
                _ => return DefSubclassProc(hwnd, message, wparam, lparam),
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
            return 1;
        }
        WM_NCLBUTTONDOWN if (HTLEFT as usize..=HTBOTTOMRIGHT as usize).contains(&wparam) => {
            // Windows only sizes windows of this style. It is taken away again
            // as soon as the edge is released: with it, the board could also be
            // snapped to the edges of the screen behind the back of the app.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_THICKFRAME as isize);
            let result = DefSubclassProc(hwnd, message, wparam, lparam);
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_THICKFRAME as isize));
            return result;
        }
        WM_SIZING => {
            let result = DefSubclassProc(hwnd, message, wparam, lparam);
            let rect = &mut *(lparam as *mut RECT);
            let middle = |[left, top, right, bottom]: [i32; 4]| {
                ((left + right) as f64 / 2.0, (top + bottom) as f64 / 2.0)
            };
            let area = place()
                .map(middle)
                .and_then(|(x, y)| monitor_work_area_physical(x, y));
            let Some((left, top, right, bottom)) = area else {
                return result;
            };
            let least = |points: f64, room: f64| (points * scale()).min(room).round() as i32;
            let sized = sized_rect(
                [rect.left, rect.top, rect.right, rect.bottom],
                wparam as u32,
                [left, top, right, bottom].map(|edge| edge as i32),
                (
                    least(WINDOW_MIN_SIZE.0, right - left),
                    least(WINDOW_MIN_SIZE.1, bottom - top),
                ),
            );
            [rect.left, rect.top, rect.right, rect.bottom] = sized;
            return 1;
        }
        WM_NCLBUTTONDOWN if wparam == HTCAPTION as usize => {
            // Returns when the drag, or a mere click, is over. The move loop
            // swallowed the release, so egui has to be told.
            let result = DefSubclassProc(hwnd, message, wparam, lparam);
            PostMessageW(hwnd, WM_LBUTTONUP, 0, lparam_of_cursor(hwnd));
            return result;
        }
        WM_ENTERSIZEMOVE => {
            *started_at() = place();
            MAIN_IN_HAND.store(true, Ordering::SeqCst);
        }
        WM_MOVING => {
            let result = DefSubclassProc(hwnd, message, wparam, lparam);
            let rect = &mut *(lparam as *mut RECT);
            let size = (rect.right - rect.left, rect.bottom - rect.top);
            // The monitor under the pointer, so other monitors can be reached.
            let area =
                cursor_position().and_then(|(x, y)| monitor_work_area_physical(x as f64, y as f64));
            if let Some(area) = area {
                let (x, y) = clamp_to_area(
                    area,
                    (rect.left as f64, rect.top as f64),
                    (size.0 as f64, size.1 as f64),
                );
                (rect.left, rect.top) = (x as i32, y as i32);
                (rect.right, rect.bottom) = (rect.left + size.0, rect.top + size.1);
                return 1;
            }
            return result;
        }
        WM_WINDOWPOSCHANGED => {
            const SAME_PLACE: u32 = SWP_NOMOVE | SWP_NOSIZE;
            let changed = (*(lparam as *const WINDOWPOS)).flags & SAME_PLACE != SAME_PLACE;
            if changed {
                move_blur_along(hwnd);
            }
        }
        WM_EXITSIZEMOVE => {
            MAIN_IN_HAND.store(false, Ordering::SeqCst);
            let started = started_at().take();
            // A click without movement leaves the window where it was.
            if let (Some(from), Some(to)) = (started, place()) {
                let size = |rect: [i32; 4]| (rect[2] - rect[0], rect[3] - rect[1]);
                if from != to {
                    *MAIN_DROPPED_AT
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some((to, size(from) != size(to)));
                }
            }
        }
        _ => {}
    }
    let result = DefSubclassProc(hwnd, message, wparam, lparam);
    if message == taskbar_created_message() && TASKBAR_BUTTON.load(Ordering::SeqCst) {
        // Explorer restarted, and winit has just removed the button again.
        set_taskbar_button(true);
    }
    result
}

fn taskbar_created_message() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MESSAGE.get_or_init(|| {
        let name: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(name.as_ptr())
        }
    })
}

/// Hand the pressed left button over to the native window move loop.
///
/// Not `ViewportCommand::StartDrag`: winit then waits for WM_EXITSIZEMOVE,
/// which never comes when the button is released before the loop starts, and
/// ignores every later drag. `main_drag_proc` ends the press instead.
fn begin_main_drag() {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::ReleaseCapture,
        WindowsAndMessaging::{PostMessageW, HTCAPTION, WM_NCLBUTTONDOWN},
    };

    if let (Some(hwnd), Some((x, y))) = (find_app_window(), cursor_position()) {
        let point = (x as u16 as u32 | (y as u16 as u32) << 16) as isize;
        unsafe {
            ReleaseCapture();
            PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, point);
        }
    }
}

/// Whether the weather window should have a taskbar button now.
static TASKBAR_BUTTON: AtomicBool = AtomicBool::new(false);

/// Show or remove the taskbar button of the weather window. The hidden 1x1
/// host window must not have one, so it follows opening and closing.
fn set_taskbar_button(show: bool) {
    use windows::Win32::{
        Foundation::HWND,
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Shell::{ITaskbarList, TaskbarList},
    };

    TASKBAR_BUTTON.store(show, Ordering::SeqCst);
    let Some(hwnd) = find_app_window() else {
        return;
    };
    // winit has already initialized COM on the UI thread.
    let result = unsafe {
        CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER).and_then(
            |list| {
                list.HrInit()?;
                if show {
                    list.AddTab(HWND(hwnd))
                } else {
                    list.DeleteTab(HWND(hwnd))
                }
            },
        )
    };
    if let Err(error) = result {
        host_backdrop_log(&format!("taskbar button: {error}"));
    }
}

/// Give a window the icon of the executable, in the exact sizes Windows asks
/// for.
fn set_window_icon(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            WindowsAndMessaging::{
                LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, SM_CXICON,
                SM_CXSMICON, WM_SETICON,
            },
        },
    };

    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                1 as *const u16, // set in build.rs
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}

/// Minimized with its taskbar button, unlike the hidden 1x1 host.
fn main_window_is_minimized() -> bool {
    find_app_window().is_some_and(|hwnd| unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(hwnd) != 0
    })
}

/// Turn the minimized weather window into the off-screen host without
/// showing it on the way.
fn park_minimized_main_window() {
    use windows_sys::Win32::{
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK},
        UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
        },
    };

    let Some(hwnd) = find_app_window() else {
        return;
    };
    let cloak = |on: i32| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK as u32,
            &on as *const i32 as *const std::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
    };
    cloak(1);
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            HOST_HIDDEN_POSITION[0] as i32,
            HOST_HIDDEN_POSITION[1] as i32,
            1,
            1,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
    cloak(0);
}

/// Must be called on the UI thread, which owns the window.
fn install_main_drag_proc() {
    static INSTALLED: AtomicUsize = AtomicUsize::new(0);
    if let Some(hwnd) = find_app_window() {
        if INSTALLED.load(Ordering::SeqCst) != hwnd as usize
            && unsafe {
                windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(main_drag_proc), 1, 0)
            } != 0
        {
            INSTALLED.store(hwnd as usize, Ordering::SeqCst);
        }
    }
}

fn hide_backdrop_window(surface: GlassSurface, state: &mut BackdropState) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    // Opaque first, so the card is never translucent without its blur.
    set_glass_active(surface, false);
    if state.shown.take().is_some() {
        if let Some(window) = &state.window {
            unsafe {
                ShowWindow(window.hwnd, SW_HIDE);
            }
        }
    }
}

/// Bring one backdrop in line with its target. Reads the native state and
/// returns without touching any window when nothing changed.
fn track_backdrop(
    compositor: &windows::UI::Composition::Compositor,
    surface: GlassSurface,
    state: &mut BackdropState,
    transparency_enabled: bool,
) {
    use windows::Foundation::Numerics::{Vector2, Vector3};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
        SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    let wanted = state
        .wanted
        .filter(|command| command.visible && transparency_enabled && !state.failed);
    let target_rect = wanted.and_then(|command| {
        let target = command.target_hwnd as windows_sys::Win32::Foundation::HWND;
        glass_target_rect(target).map(|rect| (command, target, rect))
    });
    let Some((command, target, rect)) = target_rect else {
        hide_backdrop_window(surface, state);
        return;
    };

    if state.window.is_none() {
        match create_backdrop_window(compositor, surface) {
            Ok(window) => {
                host_backdrop_log(&format!(
                    "liquid glass: {} HostBackdropBrush backdrop window created",
                    surface.label()
                ));
                if surface == GlassSurface::Flyout {
                    FLYOUT_BACKDROP_HWND.store(window.hwnd as usize, Ordering::SeqCst);
                }
                state.window = Some(window);
            }
            Err(error) => {
                state.failed = true;
                host_backdrop_log(&format!(
                    "liquid glass: {} backdrop failed ({error}); using solid black card",
                    surface.label()
                ));
                hide_backdrop_window(surface, state);
                return;
            }
        }
    }
    let Some(window) = state.window.as_ref() else {
        return;
    };
    let placement = BackdropPlacement {
        target_hwnd: command.target_hwnd,
        rect,
        inset_px: command.inset_px,
        radius_px: command.radius_px,
    };
    if state.shown == Some(placement) && backdrop_is_glued(target, window.hwnd, rect) {
        state.z_failures = 0;
        set_glass_active(surface, true);
        return;
    }

    let [left, top, right, bottom] = rect;
    let (width, height) = (right - left, bottom - top);
    let size_changed = state.shown.is_none_or(|shown| {
        (shown.rect[2] - shown.rect[0], shown.rect[3] - shown.rect[1]) != (width, height)
            || shown.inset_px != command.inset_px
            || shown.radius_px != command.radius_px
    });
    if size_changed {
        let [inset_x, inset_y] = command.inset_px;
        let size = Vector2 {
            X: (width - inset_x * 2).max(1) as f32,
            Y: (height - inset_y * 2).max(1) as f32,
        };
        let shape = || -> windows::core::Result<()> {
            window.root.SetOffset(Vector3 {
                X: inset_x as f32,
                Y: inset_y as f32,
                Z: 0.0,
            })?;
            window.root.SetSize(size)?;
            for layer in &window.layers {
                layer.SetSize(size)?;
            }
            window.geometry.SetSize(size)?;
            window.geometry.SetCornerRadius(Vector2 {
                X: command.radius_px,
                Y: command.radius_px,
            })
        };
        if let Err(error) = shape() {
            state.failed = true;
            host_backdrop_log(&format!(
                "liquid glass: {} backdrop resize failed ({error}); using solid black card",
                surface.label()
            ));
            hide_backdrop_window(surface, state);
            return;
        }
    }

    unsafe {
        // Join the target's z-order band (topmost temporary surfaces,
        // normal weather window/Settings) once. Doing this on every update
        // briefly lifted the blur above its own window.
        let target_topmost = window_is_topmost(target);
        if window_is_topmost(window.hwnd) != target_topmost {
            SetWindowPos(
                window.hwnd,
                if target_topmost {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        // Then directly below the target.
        SetWindowPos(
            window.hwnd,
            target,
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
        );
    }
    HOST_BACKDROP_PLACEMENTS.fetch_add(1, Ordering::SeqCst);
    let glued = backdrop_is_glued(target, window.hwnd, rect);
    state.shown = Some(placement);
    if glued {
        state.z_failures = 0;
        set_glass_active(surface, true);
        return;
    }
    set_glass_active(surface, false);
    state.z_failures += 1;
    if state.z_failures >= HOST_BACKDROP_MAX_Z_FAILURES {
        state.failed = true;
        host_backdrop_log(&format!(
            "liquid glass: {} backdrop cannot stay below its window; using solid black card",
            surface.label()
        ));
        hide_backdrop_window(surface, state);
    }
}

fn host_backdrop_thread(receiver: Receiver<BackdropCommand>) {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, KillTimer, SetTimer, TranslateMessage, MSG,
    };

    unsafe {
        HOST_BACKDROP_THREAD_ID.store(GetCurrentThreadId() as u64, Ordering::SeqCst);
    }
    // Windows.UI.Composition objects must be created and used on a thread
    // with a DispatcherQueue; this thread pumps Win32 messages, which also
    // delivers the wake message posted by send_backdrop_command.
    let options = windows::Win32::System::WinRT::DispatcherQueueOptions {
        dwSize: std::mem::size_of::<windows::Win32::System::WinRT::DispatcherQueueOptions>() as u32,
        threadType: windows::Win32::System::WinRT::DQTYPE_THREAD_CURRENT,
        apartmentType: windows::Win32::System::WinRT::DQTAT_COM_STA,
    };
    let controller =
        match unsafe { windows::Win32::System::WinRT::CreateDispatcherQueueController(options) } {
            Ok(controller) => controller,
            Err(error) => {
                host_backdrop_log(&format!(
                "liquid glass: DispatcherQueue creation failed ({error}); using solid black card"
            ));
                return;
            }
        };
    let compositor = match windows::UI::Composition::Compositor::new() {
        Ok(compositor) => compositor,
        Err(error) => {
            host_backdrop_log(&format!(
                "liquid glass: Compositor creation failed ({error}); using solid black card"
            ));
            return;
        }
    };
    host_backdrop_log("liquid glass: Windows.UI.Composition HostBackdropBrush ready");

    let mut states: [BackdropState; GLASS_SURFACES] = Default::default();
    let mut timer = 0usize;
    let mut transparency_enabled = windows_transparency_enabled();
    let mut transparency_checked = Instant::now();
    if !transparency_enabled {
        host_backdrop_log("liquid glass: Windows transparency is off; using solid black card");
    }
    loop {
        // Take every queued command before looking at the windows.
        loop {
            match receiver.try_recv() {
                Ok(command) => states[command.surface as usize].wanted = Some(command),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if transparency_checked.elapsed() >= Duration::from_secs(2) {
            transparency_checked = Instant::now();
            let enabled = windows_transparency_enabled();
            if enabled != transparency_enabled {
                transparency_enabled = enabled;
                host_backdrop_log(if enabled {
                    "liquid glass: Windows transparency is on; glass enabled"
                } else {
                    "liquid glass: Windows transparency is off; using solid black card"
                });
            }
        }
        for surface in GlassSurface::ALL {
            track_backdrop(
                &compositor,
                surface,
                &mut states[surface as usize],
                transparency_enabled,
            );
        }
        // Track only while a surface is open; otherwise sleep until the next
        // command.
        let tracking = states
            .iter()
            .any(|state| !state.failed && state.wanted.is_some_and(|command| command.visible));
        unsafe {
            if tracking && timer == 0 {
                timer = SetTimer(std::ptr::null_mut(), 0, HOST_BACKDROP_TRACK_MS, None);
            } else if !tracking && timer != 0 {
                KillTimer(std::ptr::null_mut(), timer);
                timer = 0;
            }
            let mut message: MSG = std::mem::zeroed();
            if GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    for slot in &GLASS_ACTIVE_SINCE {
        slot.store(0, Ordering::SeqCst);
    }
    drop(controller);
}

fn apply_liquid_glass_native(
    title: &'static str,
    state: &GlassNativeState,
    pixels_per_point: f32,
    inset_points: [f32; 2],
    radius_points: f32,
) {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::{
            Dwm::{
                DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
                DWMWA_WINDOW_CORNER_PREFERENCE,
            },
            Gdi::{
                GetStockObject, RedrawWindow, BLACK_BRUSH, RDW_ALLCHILDREN, RDW_ERASE,
                RDW_INVALIDATE, RDW_UPDATENOW,
            },
        },
        UI::WindowsAndMessaging::{
            GetClassLongPtrW, GetClientRect, SetClassLongPtrW, GCLP_HBRBACKGROUND,
        },
    };

    let Some(hwnd) = find_window_by_title(title) else {
        return;
    };
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(hwnd, &mut client) } == 0 {
        return;
    }
    let width = (client.right - client.left).max(0) as u64;
    let height = (client.bottom - client.top).max(0) as u64;
    if width == 0 || height == 0 {
        return;
    }
    if let Some(surface) = GlassSurface::from_title(title) {
        show_glass_backdrop(surface, hwnd, pixels_per_point, inset_points, radius_points);
    }
    let size_key = (width << 32) | height;
    let hwnd_value = hwnd as usize;
    let light_key = if ui_light_theme() { 2 } else { 1 };
    if state.prepared_hwnd.load(Ordering::SeqCst) == hwnd_value
        && state.prepared_size.load(Ordering::SeqCst) == size_key
        && state.prepared_light.load(Ordering::SeqCst) == light_key
    {
        return;
    }

    unsafe {
        // Same black-class-background rule as ensure_no_activate: black is
        // the transparent key for the GDI redirection surface under the
        // DirectComposition swapchain, so the blurred backdrop window
        // behind this surface shows through the clear egui tint.
        let black_brush = GetStockObject(BLACK_BRUSH) as isize;
        if GetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND) != black_brush as usize {
            SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, black_brush);
        }

        let dark_mode = u32::from(!ui_light_theme());
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark_mode as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let border_color = 0xFFFF_FFFEu32; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &border_color as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        // No DWMWA_SYSTEMBACKDROP_TYPE / DwmEnableBlurBehindWindow here:
        // system backdrop would paint a rectangular slab across the whole
        // window (including the shadow margin), and blur-behind has been a
        // no-op since Windows 8. Real shaped blur comes from the separate
        // HostBackdropBrush window synced above.
        // egui paints the 22-point liquid-glass radius itself; DWM must not
        // add a second, smaller corner clip or border.
        let corner_preference = 1u32; // DWMWCP_DONOTROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner_preference as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        if state.prepared_hwnd.load(Ordering::SeqCst) != hwnd_value {
            RedrawWindow(
                hwnd,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
        }
    }
    state.prepared_hwnd.store(hwnd_value, Ordering::SeqCst);
    state.prepared_size.store(size_key, Ordering::SeqCst);
    state.prepared_light.store(light_key, Ordering::SeqCst);
}

fn light_theme_from_dword(value: u32) -> bool {
    value != 0
}

/// Read the Windows system (taskbar/Start) theme, not the app theme.
///
/// `SystemUsesLightTheme` is the Personalize value Explorer uses for the
/// taskbar. Reading it directly avoids spawning `reg.exe` and lets the tray
/// icon switch between dark text on a light taskbar and white on a dark one.
fn taskbar_uses_light_theme() -> Option<bool> {
    personalize_dword("SystemUsesLightTheme").map(light_theme_from_dword)
}

/// The Windows "Transparency effects" switch; on when the value is missing.
fn windows_transparency_enabled() -> bool {
    personalize_dword("EnableTransparency") != Some(0)
}

/// "Animation effects" in the Windows accessibility settings. On when it
/// cannot be read.
fn windows_animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled: windows_sys::Win32::Foundation::BOOL = 1;
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut windows_sys::Win32::Foundation::BOOL).cast(),
            0,
        )
    };
    read == 0 || enabled != 0
}

fn personalize_dword(name: &str) -> Option<u32> {
    registry_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        name,
    )
}

fn registry_dword(subkey: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let subkey: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut value = 0u32;
    let mut value_size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut std::ffi::c_void,
            &mut value_size,
        )
    };
    (status == 0 && value_size == std::mem::size_of::<u32>() as u32).then_some(value)
}

/// The Windows app theme: `AppsUseLightTheme` is what Settings > Colors >
/// "Choose your mode" writes for apps. Older/custom setups may only carry
/// the system value, so that is the fallback; with neither, dark matches
/// the app's historical appearance.
fn windows_app_uses_light_theme() -> bool {
    personalize_dword("AppsUseLightTheme")
        .or_else(|| personalize_dword("SystemUsesLightTheme"))
        .map(light_theme_from_dword)
        .unwrap_or(false)
}

/// Resolve a stored theme choice to the effective light/dark state.
fn theme_is_light(theme: &str) -> bool {
    match theme.trim().to_ascii_lowercase().as_str() {
        "light" | "sáng" => true,
        "system" | "auto" | "windows" | "theo windows" => windows_app_uses_light_theme(),
        _ => false,
    }
}

/// Registry accent DWORDs are stored `0xAABBGGRR` (blue and red swapped
/// versus a normal ARGB colour). A zero alpha byte still means the colour
/// is present; only an all-zero value is treated as missing.
fn accent_from_abgr(value: u32) -> Option<egui::Color32> {
    (value & 0x00FF_FFFF != 0).then(|| {
        egui::Color32::from_rgb(
            (value & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            ((value >> 16) & 0xFF) as u8,
        )
    })
}

/// `DwmGetColorizationColor` reports `0xAARRGGBB`. It can be a blended
/// colour rather than the base accent, so it is only the last fallback.
fn accent_from_argb(value: u32) -> Option<egui::Color32> {
    (value & 0x00FF_FFFF != 0).then(|| {
        egui::Color32::from_rgb(
            ((value >> 16) & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            (value & 0xFF) as u8,
        )
    })
}

/// The current Windows accent and its inactive variant, if Windows has
/// them. The DWM values are the ones title bars use; Explorer's accent
/// values cover setups where DWM has not written its own yet.
fn windows_accent_colors() -> (Option<egui::Color32>, Option<egui::Color32>) {
    let active = registry_dword(r"Software\Microsoft\Windows\DWM", "AccentColor")
        .and_then(accent_from_abgr)
        .or_else(|| {
            registry_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
                "AccentColorMenu",
            )
            .and_then(accent_from_abgr)
        })
        .or_else(|| {
            registry_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
                "StartColorMenu",
            )
            .and_then(accent_from_abgr)
        })
        .or_else(dwm_colorization_color);
    let inactive = registry_dword(r"Software\Microsoft\Windows\DWM", "AccentColorInactive")
        .and_then(accent_from_abgr);
    (active, inactive)
}

fn dwm_colorization_color() -> Option<egui::Color32> {
    use windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor;

    let mut color = 0u32;
    let mut opaque = 0i32;
    let status = unsafe { DwmGetColorizationColor(&mut color, &mut opaque) };
    (status >= 0).then(|| accent_from_argb(color)).flatten()
}

/// Keep the context menu above the taskbar/flyout without stealing focus
/// back after the user clicks elsewhere. Focus-loss handling in the menu
/// viewport closes it; this only restores z-order while it is open.
fn reassert_context_menu_native(rect: [f64; 4]) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW,
    };

    let Some(hwnd) = find_window_by_title(CONTEXT_MENU_TITLE) else {
        return;
    };
    let [x, y, width, height] = rect.map(|value| value.round() as i32);
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
        );
    }
}

// ---------------------------------------------------------------------------
// Notification-area (tray) icon
//
// Shell_NotifyIcon is used directly: the icon is only a temperature drawn at
// the tray's real pixel size, and the hover popup needs the raw hover events
// instead of the standard tooltip. One thread owns the message window, the
// icon and the hover timer; the UI thread only publishes what to show.
// ---------------------------------------------------------------------------

/// What the tray icon should currently show.
#[derive(Debug, Clone, PartialEq)]
struct TrayLook {
    text: String,
    tooltip: String,
    light_taskbar: bool,
    size: i32,
}

struct TrayShared {
    hwnd: AtomicUsize,
    look: Mutex<TrayLook>,
    /// Icon rectangle in physical pixels at the last mouse interaction.
    anchor: Mutex<PhysicalRect>,
    hovered: AtomicBool,
}

static TRAY: TrayShared = TrayShared {
    hwnd: AtomicUsize::new(0),
    look: Mutex::new(TrayLook {
        text: String::new(),
        tooltip: String::new(),
        light_taskbar: false,
        size: 0,
    }),
    anchor: Mutex::new((0.0, 0.0, 0.0, 0.0)),
    hovered: AtomicBool::new(false),
};

const TRAY_ICON_ID: u32 = 1;
const TRAY_CALLBACK_MESSAGE: u32 = 0x8000 + 0x51; // WM_APP + 0x51
const TRAY_UPDATE_MESSAGE: u32 = 0x8000 + 0x52;
const TRAY_WAKE_MESSAGE: u32 = 0x8000 + 0x53;
/// Left button pressed (wparam 1) or released (0) anywhere; the position is
/// packed in lparam.
const TRAY_BUTTON_MESSAGE: u32 = 0x8000 + 0x54;
const TRAY_HOVER_TIMER: usize = 1;
const TRAY_RETRY_TIMER: usize = 2;
const TRAY_FOREGROUND_TIMER: usize = 3;
const TRAY_PRESS_TIMER: usize = 4;
const TRAY_HOVER_POLL_MS: u32 = 50;
const TRAY_PRESS_POLL_MS: u32 = 25;
const TRAY_FOREGROUND_POLL_MS: u32 = 100;
const TRAY_HOVER_OPEN_MS: u64 = 250;
const TRAY_HOVER_CLOSE_MS: u64 = 120;
/// The shell can report one activation twice (double-click, Enter key).
const TRAY_CLICK_DEBOUNCE_MS: u64 = 300;
/// Holding the left button on the icon this long opens the hourly popup.
const TRAY_HOLD_MS: u64 = 500;
/// A click the shell reports this long after a release still belongs to it.
const TRAY_RELEASE_GRACE_MS: u64 = 1_000;

/// The popup of a long press shows; the tray thread then watches for Esc.
static POPUP_HELD: AtomicBool = AtomicBool::new(false);

/// Text drawn in the tray icon. The degree sign is dropped when three
/// characters already fill the icon.
fn tray_icon_text(temperature: Option<f64>, failed: bool, has_location: bool) -> String {
    match temperature.filter(|value| value.is_finite()) {
        Some(value) => {
            let digits = format!("{}", value.round() as i64);
            if digits.len() >= 3 {
                digits
            } else {
                format!("{digits}°")
            }
        }
        None if !has_location => "?".into(),
        None if failed => "!".into(),
        None => "...".into(),
    }
}

/// Decides when the hover popup is open from "is the pointer on the icon".
#[derive(Debug, Default)]
struct HoverState {
    entered: Option<u64>,
    left: Option<u64>,
    open: bool,
    /// Set by a click: stay closed until the pointer leaves the icon.
    suppressed: bool,
}

impl HoverState {
    /// Returns true while the pointer still has to be polled.
    fn step(&mut self, inside: bool, now: u64) -> bool {
        if inside {
            self.left = None;
            let entered = *self.entered.get_or_insert(now);
            if !self.suppressed && now.saturating_sub(entered) >= TRAY_HOVER_OPEN_MS {
                self.open = true;
            }
            return true;
        }
        let left = *self.left.get_or_insert(now);
        if now.saturating_sub(left) < TRAY_HOVER_CLOSE_MS {
            return true;
        }
        *self = Self::default();
        false
    }

    fn click(&mut self) {
        self.open = false;
        self.suppressed = true;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PressPhase {
    #[default]
    Idle,
    /// Down on the icon, or released again before it became a long press.
    Pressed,
    /// Was held long enough.
    Held,
    /// The pointer left the icon with the button down.
    Dragged,
}

/// Tells click, long press, drag and double-click on the tray icon apart, so
/// that one press never does two things.
#[derive(Debug, Default)]
struct PressState {
    phase: PressPhase,
    since: u64,
    released: Option<u64>,
    /// Second press of a double-click: the first one already did its action.
    double: bool,
}

impl PressState {
    /// The button went down on the icon.
    fn down(&mut self, now: u64, double_click_ms: u64) {
        let clicked =
            self.released.is_some() && matches!(self.phase, PressPhase::Pressed | PressPhase::Idle);
        *self = Self {
            phase: PressPhase::Pressed,
            since: now,
            released: None,
            double: clicked && now.saturating_sub(self.since) <= double_click_ms,
        };
    }

    /// Still undecided between a click and a long press.
    fn waiting(&self) -> bool {
        self.phase == PressPhase::Pressed && self.released.is_none()
    }

    /// Returns true once, when the press becomes a long press.
    fn step(&mut self, inside: bool, now: u64) -> bool {
        if !self.waiting() {
            return false;
        }
        if !inside {
            self.phase = PressPhase::Dragged;
        } else if now.saturating_sub(self.since) >= TRAY_HOLD_MS {
            self.phase = PressPhase::Held;
        }
        self.phase == PressPhase::Held
    }

    /// The button went up. Like `step`, for a release before the next poll.
    fn up(&mut self, inside: bool, now: u64) -> bool {
        let held = self.step(inside, now);
        self.released.get_or_insert(now);
        held
    }

    /// Whether a click reported by the shell counts. Without a recent press
    /// (touch, no mouse hook) it does.
    fn click(&mut self, now: u64) -> bool {
        let recent = self
            .released
            .is_none_or(|at| now.saturating_sub(at) < TRAY_RELEASE_GRACE_MS);
        self.released.get_or_insert(now);
        match self.phase {
            _ if !recent => true,
            PressPhase::Idle => true,
            PressPhase::Pressed => !self.double,
            PressPhase::Held | PressPhase::Dragged => false,
        }
    }
}

/// Whether the hover popup shows together with the right-click menu.
#[derive(Debug, Default)]
struct PopupWithMenu {
    menu_open: bool,
    /// The popup was showing when the menu opened, so both stay until the
    /// menu closes, wherever the pointer goes.
    pinned: bool,
    /// Closed together with the menu: stay closed until the pointer leaves
    /// the icon.
    dismissed: bool,
    /// Opened by a long press: stays without the pointer until it is closed.
    held: bool,
}

impl PopupWithMenu {
    fn popup_open(&self, hovered: bool) -> bool {
        if self.menu_open {
            self.pinned
        } else {
            self.held || hovered && !self.dismissed
        }
    }

    /// Long press on the icon: keep the popup, open it if necessary. An open
    /// menu goes away.
    fn hold(&mut self) {
        *self = Self {
            held: true,
            ..Self::default()
        };
    }

    /// Close the popup of a long press, also with the pointer on the icon.
    /// Returns whether there was one.
    fn release(&mut self) -> bool {
        let held = std::mem::take(&mut self.held);
        self.dismissed |= held;
        held
    }

    /// Right click on the icon toggles the menu and never closes the popup
    /// under the pointer. Returns whether the menu is open now.
    fn right_click(&mut self, hovered: bool) -> bool {
        if self.menu_open {
            *self = Self::default();
        } else {
            self.pinned = self.popup_open(hovered);
            self.held = false;
            self.menu_open = true;
        }
        self.menu_open
    }

    /// Notice a menu closed by Esc, a click outside, a menu item or a left
    /// click on the icon; the popup goes with it.
    fn sync(&mut self, hovered: bool, menu_open: bool) {
        if self.menu_open && !menu_open {
            *self = Self {
                dismissed: true,
                ..Self::default()
            };
        }
        if !hovered {
            self.dismissed = false;
        }
    }
}

/// Coverage mask (one byte per pixel) of the icon text, sized to fill a
/// `size` x `size` icon.
fn tray_text_mask(text: &str, size: usize) -> Vec<u8> {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

    let mut mask = vec![0u8; size * size];
    let Ok(font) = FontRef::try_from_slice(include_bytes!("../assets/Lato-Regular.ttf")) else {
        return mask;
    };
    let edge = size as f32;
    let degree = text.ends_with('°');
    let glyphs = text.trim_end_matches('°');
    // The degree sign is a small ring: a font glyph is unreadable at 16-20
    // pixels and takes room the digits need.
    let ring = if degree { edge * 0.24 } else { 0.0 };
    let room = edge - ring;

    // Measure at a reference size, then fit: digits as tall as possible,
    // condensed to no less than 78% of their normal width.
    let reference = 100.0;
    let measure = font.as_scaled(PxScale::from(reference));
    let unit_width: f32 = glyphs
        .chars()
        .map(|ch| measure.h_advance(font.glyph_id(ch)))
        .sum::<f32>()
        .max(1.0)
        / reference;
    let cap = font
        .outline_glyph(font.glyph_id('0').with_scale(reference))
        .map(|glyph| glyph.px_bounds().height() / reference)
        .unwrap_or(0.6);
    let height = (edge * 0.74 / cap).min(room / (unit_width * 0.78));
    let width = height.min(room / unit_width);
    let scale = PxScale {
        x: width,
        y: height,
    };
    let scaled = font.as_scaled(scale);
    let digits_height = (height * cap).round();
    let baseline = ((edge + digits_height) / 2.0).round();
    let mut x = ((room - unit_width * width) / 2.0).max(0.0);
    let mut plot = |px: i32, py: i32, coverage: f32| {
        if (0..size as i32).contains(&px) && (0..size as i32).contains(&py) {
            let slot = &mut mask[py as usize * size + px as usize];
            *slot = (*slot).max((coverage.clamp(0.0, 1.0) * 255.0) as u8);
        }
    };
    for ch in glyphs.chars() {
        let id = font.glyph_id(ch);
        // Two passes slightly apart thicken the regular weight, which would
        // otherwise look faint on the taskbar.
        for shift in [-0.02, 0.02] {
            let position = ab_glyph::point(x + shift * height, baseline);
            if let Some(outline) = font.outline_glyph(id.with_scale_and_position(scale, position)) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    plot(
                        bounds.min.x as i32 + gx as i32,
                        bounds.min.y as i32 + gy as i32,
                        // Lift the edges for contrast at tiny sizes.
                        coverage.powf(0.75),
                    );
                });
            }
        }
        x += scaled.h_advance(id);
    }
    if degree {
        let radius = ring * 0.34;
        let half_stroke = (edge * 0.035).max(0.5);
        let center = (
            (x + ring * 0.5).min(edge - radius - half_stroke),
            baseline - digits_height + radius + half_stroke,
        );
        for py in 0..size as i32 {
            for px in 0..size as i32 {
                let dx = px as f32 + 0.5 - center.0;
                let dy = py as f32 + 0.5 - center.1;
                let distance = ((dx * dx + dy * dy).sqrt() - radius).abs();
                plot(px, py, half_stroke + 0.5 - distance);
            }
        }
    }
    mask
}

fn create_tray_hicon(look: &TrayLook) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    let size = look.size.clamp(16, 64) as usize;
    let mask = tray_text_mask(&look.text, size);
    // Dark text on a light taskbar, white on a dark one.
    let shade = if look.light_taskbar { 28u8 } else { 255u8 };
    let bgra: Vec<u8> = mask
        .iter()
        .flat_map(|alpha| [shade, shade, shade, *alpha])
        .collect();
    // 1-bit AND mask, rows padded to 16 bits; ignored for alpha icons.
    let and_mask = vec![0u8; size.div_ceil(16) * 2 * size];
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::CreateIcon(
            std::ptr::null_mut(),
            size as i32,
            size as i32,
            1,
            32,
            and_mask.as_ptr(),
            bgra.as_ptr(),
        )
    }
}

fn tray_notify_data(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::UI::Shell::NOTIFYICONDATAW {
    use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;

    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ICON_ID;
    data
}

/// Take the icon out of the tray. Needed on every exit path, otherwise a
/// dead icon stays until the pointer passes over it.
fn remove_tray_icon() {
    let hwnd = TRAY.hwnd.swap(0, Ordering::SeqCst);
    if hwnd != 0 {
        let data = tray_notify_data(hwnd as _);
        unsafe {
            windows_sys::Win32::UI::Shell::Shell_NotifyIconW(
                windows_sys::Win32::UI::Shell::NIM_DELETE,
                &data,
            );
        }
    }
}

fn tray_icon_rect() -> Option<PhysicalRect> {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER},
    };

    let hwnd = TRAY.hwnd.load(Ordering::SeqCst);
    if hwnd == 0 {
        return None;
    }
    let mut id: NOTIFYICONIDENTIFIER = unsafe { std::mem::zeroed() };
    id.cbSize = std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32;
    id.hWnd = hwnd as _;
    id.uID = TRAY_ICON_ID;
    let mut rect: RECT = unsafe { std::mem::zeroed() };
    let found = unsafe { Shell_NotifyIconGetRect(&id, &mut rect) } == 0;
    (found && rect.right > rect.left && rect.bottom > rect.top).then_some((
        rect.left as f64,
        rect.top as f64,
        rect.right as f64,
        rect.bottom as f64,
    ))
}

/// The icon rectangle to use for a message that came from `point`. For an
/// icon in the hidden-icons panel Windows can report the "^" button instead,
/// so a rectangle without the point is replaced by a small area around it.
fn icon_rect_near(reported: Option<PhysicalRect>, point: (i32, i32)) -> PhysicalRect {
    reported
        .filter(|rect| point_in_rect(point, *rect))
        .unwrap_or_else(|| {
            let (x, y) = (point.0 as f64, point.1 as f64);
            (x - 16.0, y - 16.0, x + 16.0, y + 16.0)
        })
}

fn cursor_position() -> Option<(i32, i32)> {
    let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    (unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) } != 0)
        .then_some((point.x, point.y))
}

/// Whether Esc is down or was pressed since the last call. Only read, never
/// taken from the app that has the focus: the popup itself cannot have it.
fn escape_pressed() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};

    unsafe { GetAsyncKeyState(VK_ESCAPE as i32) != 0 }
}

/// Give the focus to the hidden tray window before the menu closes. Hiding
/// the active window makes Windows activate the app's next one, which is the
/// weather window: it came forward for a moment before the window chosen in
/// the menu was ready.
fn park_foreground() {
    let hwnd = TRAY.hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd as _);
        }
    }
}

/// Small-icon size of the taskbar's monitor (20 px at 125%).
fn tray_icon_size() -> i32 {
    use windows_sys::Win32::UI::{
        HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::{FindWindowW, SM_CXSMICON},
    };

    let class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    unsafe {
        let dpi = match GetDpiForWindow(FindWindowW(class.as_ptr(), std::ptr::null())) {
            0 => GetDpiForSystem(),
            dpi => dpi,
        };
        GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 64)
    }
}

/// Why there is no temperature to show.
fn tray_status(settings: &Settings, failed: bool) -> &'static str {
    let language = &settings.language;
    if !settings.has_location() && settings.board_style != "classic" {
        tr(
            language,
            "Thêm một thành phố ở bảng Thành phố.",
            "Add a city in the Cities panel.",
        )
    } else if !settings.has_location() {
        tr(
            language,
            "Chọn một thành phố trong Cài đặt.",
            "Choose a city in Settings.",
        )
    } else if failed {
        tr(
            language,
            "Không tải được thời tiết.",
            "Weather unavailable.",
        )
    } else {
        tr(language, "Đang tải thời tiết...", "Loading weather...")
    }
}

fn tray_look(
    settings: &Settings,
    snapshot: Option<&WeatherSnapshot>,
    failed: bool,
    light_taskbar: bool,
) -> TrayLook {
    let language = &settings.language;
    let temperature = snapshot.map(|weather| weather.current_temperature);
    TrayLook {
        text: tray_icon_text(temperature, failed, settings.has_location()),
        tooltip: match snapshot {
            Some(weather) => format!(
                "{}: {}°{}, {}",
                settings.shown_name(),
                weather.current_temperature.round() as i64,
                settings.unit_symbol(),
                condition_label(weather.weather_code, &weather.condition, language)
            ),
            None => format!("WeatherWidget: {}", tray_status(settings, failed)),
        },
        light_taskbar,
        size: tray_icon_size(),
    }
}

/// Publish a new look; the tray thread redraws only when it changed.
fn set_tray_look(look: TrayLook) {
    {
        let mut current = TRAY
            .look
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *current == look {
            return;
        }
        *current = look;
    }
    let hwnd = TRAY.hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd as _,
                TRAY_UPDATE_MESSAGE,
                0,
                0,
            );
        }
    }
}

thread_local! {
    /// Messages seen by the window procedure. They are handled in the message
    /// loop, never inside the procedure: Shell_NotifyIcon can re-enter it.
    static TRAY_QUEUE: std::cell::RefCell<Vec<(u32, usize, isize)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn tray_window_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, PostMessageW, WM_TIMER};

    let taskbar_created = TASKBAR_CREATED.with(std::cell::Cell::get);
    if matches!(
        message,
        TRAY_CALLBACK_MESSAGE | TRAY_UPDATE_MESSAGE | TRAY_BUTTON_MESSAGE | WM_TIMER
    ) || (message == taskbar_created && message != 0)
    {
        TRAY_QUEUE.with(|queue| queue.borrow_mut().push((message, wparam, lparam)));
        // The shell sends rather than posts, so make GetMessage return.
        PostMessageW(hwnd, TRAY_WAKE_MESSAGE, 0, 0);
        return 0;
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

struct TrayThread {
    hwnd: windows_sys::Win32::Foundation::HWND,
    added: bool,
    icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
    hover: HoverState,
    press: PressState,
    /// The icon at the running press; fixed, so a drag can leave it.
    press_rect: PhysicalRect,
    button_down: bool,
    last_click: Option<u64>,
    /// Pointer position of the last message from the icon itself.
    last_point: (i32, i32),
    command_tx: Sender<AppCommand>,
    ctx: egui::Context,
    log_path: PathBuf,
}

impl TrayThread {
    fn update_icon(&mut self) {
        use windows_sys::Win32::UI::{
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_MODIFY,
                NIM_SETVERSION, NOTIFYICON_VERSION_4,
            },
            WindowsAndMessaging::{DestroyIcon, SetTimer},
        };

        let look = TRAY
            .look
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let icon = create_tray_hicon(&look);
        let mut data = tray_notify_data(self.hwnd);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_CALLBACK_MESSAGE;
        data.hIcon = icon;
        // Shown by the shell only to accessibility tools and in Settings:
        // version 4 replaces the standard tooltip with our popup.
        let limit = data.szTip.len() - 1;
        for (slot, unit) in data
            .szTip
            .iter_mut()
            .zip(look.tooltip.encode_utf16().take(limit))
        {
            *slot = unit;
        }
        unsafe {
            if self.added && Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                self.added = false;
            }
            if !self.added {
                self.added = Shell_NotifyIconW(NIM_ADD, &data) != 0;
                if self.added {
                    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, &data);
                    append_log(
                        &self.log_path,
                        &format!("tray icon added: '{}' at {} px", look.text, look.size),
                    );
                } else {
                    // Explorer may still be starting at logon.
                    SetTimer(self.hwnd, TRAY_RETRY_TIMER, 2_000, None);
                }
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
        self.icon = icon;
    }

    fn icon_rect(&self) -> PhysicalRect {
        icon_rect_near(tray_icon_rect(), self.last_point)
    }

    fn remember_anchor(&self) {
        *TRAY
            .anchor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = self.icon_rect();
    }

    fn send(&self, command: AppCommand) {
        // Allowed because the shell just handed us the user's click; it lets
        // the window opened next take focus instead of flashing.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
        }
        let _ = self.command_tx.send(command);
        self.wake_ui();
    }

    fn wake_ui(&self) {
        self.ctx.request_repaint();
        wake_app_window();
    }

    fn publish_hover(&self) {
        if TRAY.hovered.swap(self.hover.open, Ordering::SeqCst) != self.hover.open {
            self.wake_ui();
        }
    }

    fn begin_press(&mut self, point: (i32, i32)) {
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::GetDoubleClickTime, WindowsAndMessaging::SetTimer,
        };

        self.press_rect = icon_rect_near(tray_icon_rect(), point);
        unsafe {
            self.press.down(monotonic_ms(), GetDoubleClickTime() as u64);
            SetTimer(self.hwnd, TRAY_PRESS_TIMER, TRAY_PRESS_POLL_MS, None);
        }
    }

    /// The left button changed somewhere on the screen.
    fn mouse_button(&mut self, pressed: bool, point: (i32, i32)) {
        self.button_down = pressed;
        if !pressed {
            if self
                .press
                .up(point_in_rect(point, self.press_rect), monotonic_ms())
            {
                self.long_press();
            }
            return;
        }
        if POPUP_HELD.load(Ordering::SeqCst) {
            // Maybe a click outside the popup: do not wait for the wake pump.
            self.wake_ui();
        }
        // The position alone is not enough: for an icon in the hidden-icons
        // panel it is only known while the pointer is being followed.
        if self.hover.entered.is_some() && point_in_rect(point, self.icon_rect()) {
            self.begin_press(point);
        } else {
            self.press = PressState::default();
        }
    }

    fn poll_press(&mut self) {
        let inside = cursor_position().is_some_and(|point| point_in_rect(point, self.press_rect));
        if self.press.step(inside, monotonic_ms()) {
            self.long_press();
        }
        if !self.press.waiting() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd, TRAY_PRESS_TIMER);
            }
        }
    }

    fn long_press(&mut self) {
        // An open popup stays where it is.
        if !self.hover.open {
            *TRAY
                .anchor
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = self.press_rect;
        }
        // Forget an Esc from before.
        escape_pressed();
        // Not `send`: nothing may take the focus.
        let _ = self.command_tx.send(AppCommand::TrayHold);
        self.wake_ui();
    }

    fn poll_hover(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

        if self.press.waiting() && !self.hover.open {
            // Do not flash the popup during a click; the timer keeps running.
            return;
        }
        let inside = cursor_position().is_some_and(|point| point_in_rect(point, self.icon_rect()));
        let was_open = self.hover.open;
        let polling = self.hover.step(inside, monotonic_ms());
        if self.hover.open && !was_open {
            self.remember_anchor();
        }
        self.publish_hover();
        unsafe {
            if polling {
                SetTimer(self.hwnd, TRAY_HOVER_TIMER, TRAY_HOVER_POLL_MS, None);
            } else {
                KillTimer(self.hwnd, TRAY_HOVER_TIMER);
            }
        }
    }

    fn handle(&mut self, message: u32, wparam: usize, lparam: isize) {
        use windows_sys::Win32::UI::{
            Shell::{NIN_POPUPOPEN, NIN_SELECT},
            WindowsAndMessaging::{
                KillTimer, WM_CONTEXTMENU, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_TIMER,
            },
        };
        const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

        match message {
            TRAY_UPDATE_MESSAGE => self.update_icon(),
            WM_TIMER if wparam == TRAY_FOREGROUND_TIMER => {
                note_foreground_window();
                if POPUP_HELD.load(Ordering::SeqCst) && escape_pressed() {
                    let _ = self.command_tx.send(AppCommand::TrayHoldEscape);
                    self.wake_ui();
                }
            }
            WM_TIMER if wparam == TRAY_PRESS_TIMER => self.poll_press(),
            TRAY_BUTTON_MESSAGE => self.mouse_button(
                wparam != 0,
                (
                    (lparam & 0xFFFF) as u16 as i16 as i32,
                    ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32,
                ),
            ),
            WM_TIMER if wparam == TRAY_HOVER_TIMER => self.poll_hover(),
            WM_TIMER if wparam == TRAY_RETRY_TIMER => {
                unsafe {
                    KillTimer(self.hwnd, TRAY_RETRY_TIMER);
                }
                self.update_icon();
            }
            TRAY_CALLBACK_MESSAGE => {
                // Version 4 packs the event in the low word and the screen
                // position, signed, in wparam.
                let event = (lparam as u32) & 0xFFFF;
                self.last_point = (
                    (wparam & 0xFFFF) as u16 as i16 as i32,
                    ((wparam >> 16) & 0xFFFF) as u16 as i16 as i32,
                );
                match event {
                    NIN_SELECT | NIN_KEYSELECT => {
                        let now = monotonic_ms();
                        let repeated = self
                            .last_click
                            .is_some_and(|last| now.saturating_sub(last) < TRAY_CLICK_DEBOUNCE_MS);
                        // The keyboard has no press to compare with.
                        let counts = event == NIN_KEYSELECT || self.press.click(now);
                        if counts && !repeated {
                            self.last_click = Some(now);
                            self.hover.click();
                            self.publish_hover();
                            self.remember_anchor();
                            self.send(AppCommand::TrayClick);
                        }
                    }
                    WM_CONTEXTMENU => {
                        // The hover popup stays; the menu opens beside it.
                        if !self.hover.open {
                            self.remember_anchor();
                        }
                        self.send(AppCommand::TrayMenu);
                    }
                    // Pressed before the pointer was being followed.
                    WM_LBUTTONDOWN if self.button_down && !self.press.waiting() => {
                        if self.press.phase == PressPhase::Idle {
                            self.begin_press(self.last_point);
                        }
                    }
                    WM_MOUSEMOVE | NIN_POPUPOPEN => self.poll_hover(),
                    _ => {}
                }
            }
            WM_TIMER | TRAY_WAKE_MESSAGE => {}
            // TaskbarCreated: Explorer restarted and lost every icon.
            _ => {
                self.added = false;
                self.update_icon();
            }
        }
    }
}

fn spawn_tray_icon(ctx: egui::Context, command_tx: Sender<AppCommand>, log_path: PathBuf) {
    std::thread::spawn(move || {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, RegisterClassW, RegisterWindowMessageW,
            SetTimer, MSG, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        let class_name: Vec<u16> = "WeatherWidgetTray\0".encode_utf16().collect();
        let created: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        let hwnd = unsafe {
            TASKBAR_CREATED.with(|slot| slot.set(RegisterWindowMessageW(created.as_ptr())));
            let instance = GetModuleHandleW(std::ptr::null());
            let mut class: WNDCLASSW = std::mem::zeroed();
            class.lpfnWndProc = Some(tray_window_proc);
            class.hInstance = instance;
            class.lpszClassName = class_name.as_ptr();
            RegisterClassW(&class);
            // A hidden top-level window: message-only windows do not get the
            // TaskbarCreated broadcast.
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            append_log(&log_path, "error: could not create the tray icon window");
            return;
        }
        TRAY.hwnd.store(hwnd as usize, Ordering::SeqCst);
        let mut tray = TrayThread {
            hwnd,
            added: false,
            icon: std::ptr::null_mut(),
            hover: HoverState::default(),
            press: PressState::default(),
            press_rect: (0.0, 0.0, 0.0, 0.0),
            button_down: false,
            last_click: None,
            last_point: (0, 0),
            command_tx,
            ctx,
            log_path,
        };
        tray.update_icon();
        note_foreground_window();
        unsafe {
            SetTimer(hwnd, TRAY_FOREGROUND_TIMER, TRAY_FOREGROUND_POLL_MS, None);
        }
        let mut message: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                DispatchMessageW(&message);
            }
            for (message, wparam, lparam) in TRAY_QUEUE.with(|queue| queue.take()) {
                tray.handle(message, wparam, lparam);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Hourly temperature popup shown while the pointer rests on the tray icon
// ---------------------------------------------------------------------------

const HOURLY_POPUP_TITLE: &str = "WeatherWidget hourly";
const HOURLY_POPUP_COLUMNS: usize = 10;
const HOURLY_POPUP_COLUMN_WIDTH: f32 = 42.0;
const HOURLY_POPUP_PADDING: f32 = 12.0;
const HOURLY_POPUP_WIDTH: f32 =
    HOURLY_POPUP_COLUMN_WIDTH * HOURLY_POPUP_COLUMNS as f32 + HOURLY_POPUP_PADDING * 2.0;
const HOURLY_POPUP_HEIGHT: f32 = 172.0;
const HOURLY_POPUP_RADIUS: f32 = 16.0;

fn hourly_popup_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(HOURLY_POPUP_TITLE)
}

#[derive(Debug, Clone, Default)]
struct HourlyPopupData {
    title: String,
    summary: String,
    /// Shown instead of the columns while there is no forecast.
    message: String,
    hours: Vec<(chrono::NaiveDateTime, f64)>,
    fahrenheit: bool,
    language: String,
}

/// The forecast from the current hour on. `hourly` starts at the city's
/// current hour at the time of the update, so hours that passed since then
/// (cached data, long refresh interval) are skipped without needing its
/// timezone.
fn hours_from_now(
    hourly: &[weather::HourlyForecast],
    updated_at: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> &[weather::HourlyForecast] {
    let passed = (now.timestamp().div_euclid(3600) - updated_at.timestamp().div_euclid(3600))
        .max(0)
        .min(hourly.len() as i64) as usize;
    &hourly[passed..]
}

fn upcoming_hours(
    hourly: &[weather::HourlyForecast],
    updated_at: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
    count: usize,
) -> Vec<(chrono::NaiveDateTime, f64)> {
    hours_from_now(hourly, updated_at, now)
        .iter()
        .filter(|hour| hour.temperature.is_finite())
        .take(count)
        .map(|hour| (hour.time, hour.temperature))
        .collect()
}

/// Column colours by absolute temperature in °C, blended between the stops:
/// icy blue, light blue, teal, yellow, orange, red. Light and dark themes
/// deliberately share this exact palette.
const TEMPERATURE_COLORS: [(f64, [u8; 3]); 6] = [
    (0.0, [190, 235, 255]),
    (10.0, [96, 190, 255]),
    (18.0, [16, 224, 160]),
    (24.0, [255, 208, 32]),
    (30.0, [255, 138, 32]),
    (38.0, [255, 48, 40]),
];

fn temperature_color(temperature: f64, fahrenheit: bool) -> egui::Color32 {
    let celsius = if fahrenheit {
        (temperature - 32.0) / 1.8
    } else {
        temperature
    };
    let stops = &TEMPERATURE_COLORS;
    let mut color = stops[0].1;
    for pair in stops.windows(2) {
        let ((from, low), (to, high)) = (pair[0], pair[1]);
        if celsius > from {
            let share = ((celsius - from) / (to - from)).min(1.0);
            color = std::array::from_fn(|channel| {
                let (low, high) = (low[channel] as f64, high[channel] as f64);
                (low + (high - low) * share).round() as u8
            });
        }
    }
    egui::Color32::from_rgb(color[0], color[1], color[2])
}

/// Column heights as a 0..=1 share. A flat day keeps similar columns instead
/// of being stretched to the full range.
fn column_shares(temperatures: &[f64]) -> Vec<f32> {
    let min = temperatures.iter().copied().fold(f64::MAX, f64::min);
    let max = temperatures.iter().copied().fold(f64::MIN, f64::max);
    let span = (max - min).max(8.0);
    let floor = max - span;
    temperatures
        .iter()
        .map(|value| (0.3 + 0.7 * (value - floor) / span) as f32)
        .collect()
}

fn paint_hourly_popup(ui: &egui::Ui, data: &HourlyPopupData) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    let text = |pos: egui::Pos2, align, text: &str, size: f32, color| {
        painter.text(pos, align, text, egui::FontId::proportional(size), color)
    };
    let header_y = rect.top() + 20.0;
    let title = text(
        egui::pos2(rect.left() + 16.0, header_y),
        egui::Align2::LEFT_CENTER,
        &data.title,
        13.5,
        flyout_palette::PRIMARY(),
    );
    // Long names win over the summary instead of overlapping it.
    let summary = painter.layout_no_wrap(
        data.summary.clone(),
        egui::FontId::proportional(13.0),
        flyout_palette::MUTED(),
    );
    let summary_left = rect.right() - 16.0 - summary.size().x;
    if summary_left > title.right() + 12.0 {
        painter.galley(
            egui::pos2(summary_left, header_y - summary.size().y / 2.0),
            summary,
            flyout_palette::MUTED(),
        );
    }
    if data.hours.is_empty() {
        text(
            rect.center() + egui::vec2(0.0, 8.0),
            egui::Align2::CENTER_CENTER,
            &data.message,
            14.0,
            flyout_palette::SECONDARY(),
        );
        return;
    }

    let temperatures: Vec<f64> = data.hours.iter().map(|(_, value)| *value).collect();
    let (bar_top, bar_bottom) = (rect.top() + 76.0, rect.top() + 140.0);
    let mut previous_date = None;
    for (index, ((time, temperature), share)) in data
        .hours
        .iter()
        .zip(column_shares(&temperatures))
        .enumerate()
    {
        let x =
            rect.left() + HOURLY_POPUP_PADDING + HOURLY_POPUP_COLUMN_WIDTH * (index as f32 + 0.5);
        if index == 0 {
            // The current hour.
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(x - HOURLY_POPUP_COLUMN_WIDTH / 2.0, rect.top() + 36.0),
                    egui::pos2(x + HOURLY_POPUP_COLUMN_WIDTH / 2.0, rect.bottom() - 8.0),
                ),
                egui::CornerRadius::same(10),
                flyout_palette::HIGHLIGHT(),
            );
        }
        text(
            egui::pos2(x, rect.top() + 48.0),
            egui::Align2::CENTER_CENTER,
            &time.format("%H:%M").to_string(),
            13.0,
            flyout_palette::PRIMARY(),
        );
        if previous_date != Some(time.date()) {
            previous_date = Some(time.date());
            let format = if is_vi(&data.language) {
                "%-d/%-m"
            } else {
                "%-m/%-d"
            };
            text(
                egui::pos2(x, rect.top() + 64.0),
                egui::Align2::CENTER_CENTER,
                &time.format(format).to_string(),
                11.0,
                flyout_palette::MUTED(),
            );
        }
        painter.line_segment(
            [egui::pos2(x, bar_top), egui::pos2(x, bar_bottom)],
            egui::Stroke::new(1.0_f32, flyout_palette::GUIDE()),
        );
        let height = (bar_bottom - bar_top) * share;
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x - 3.5, bar_bottom - height),
                egui::pos2(x + 3.5, bar_bottom),
            ),
            egui::CornerRadius::same(3),
            temperature_color(*temperature, data.fahrenheit),
        );
        text(
            egui::pos2(x, rect.top() + 153.0),
            egui::Align2::CENTER_CENTER,
            &format!("{}°", temperature.round() as i64),
            13.0,
            flyout_palette::PRIMARY(),
        );
    }
}

/// Place a tray popup next to its icon: above it (below for a taskbar at the
/// top), centred on it and kept inside the work area. All in physical pixels.
fn tray_popup_position(
    anchor: PhysicalRect,
    work_area: PhysicalRect,
    size: (f64, f64),
    gap: f64,
) -> (f64, f64) {
    let (left, top, right, bottom) = work_area;
    let max_x = (right - size.0 - gap).max(left);
    let x = ((anchor.0 + anchor.2 - size.0) / 2.0).clamp((left + gap).min(max_x), max_x);
    let icon_in_top_half = (anchor.1 + anchor.3) / 2.0 < (top + bottom) / 2.0;
    let y = if icon_in_top_half {
        anchor.3.max(top) + gap
    } else {
        anchor.1.min(bottom) - gap - size.1
    };
    (x, y.clamp(top, (bottom - size.1).max(top)))
}

fn tray_anchor() -> PhysicalRect {
    *TRAY
        .anchor
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `tray_popup_position` for the current icon and monitor, plus the size.
fn tray_popup_rect(size_points: [f32; 2], gap_points: f32, pixels_per_point: f64) -> [f64; 4] {
    let ppp = pixels_per_point.max(0.5);
    let anchor = tray_anchor();
    let size = (
        (size_points[0] as f64 * ppp).round(),
        (size_points[1] as f64 * ppp).round(),
    );
    let work_area =
        monitor_work_area_physical((anchor.0 + anchor.2) / 2.0, (anchor.1 + anchor.3) / 2.0)
            .unwrap_or((0.0, 0.0, 1920.0, 1040.0));
    let (x, y) = tray_popup_position(anchor, work_area, size, gap_points as f64 * ppp);
    [x, y, size.0, size.1]
}

/// Nudge the (possibly hidden) root window so winit delivers a frame and
/// update() can consume the refresh result. WM_NULL carries no action.
fn wake_app_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_NULL};

    if let Some(hwnd) = find_app_window() {
        unsafe {
            PostMessageW(hwnd, WM_NULL, 0, 0);
        }
    }
}

fn monitor_rects_physical(x: f64, y: f64) -> Option<(PhysicalRect, PhysicalRect)> {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    };

    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: x.round() as i32,
                y: y.round() as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        if monitor.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: std::mem::zeroed(),
            rcWork: std::mem::zeroed(),
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        Some((
            (
                info.rcMonitor.left as f64,
                info.rcMonitor.top as f64,
                info.rcMonitor.right as f64,
                info.rcMonitor.bottom as f64,
            ),
            (
                info.rcWork.left as f64,
                info.rcWork.top as f64,
                info.rcWork.right as f64,
                info.rcWork.bottom as f64,
            ),
        ))
    }
}

fn monitor_work_area_physical(x: f64, y: f64) -> Option<PhysicalRect> {
    monitor_rects_physical(x, y).map(|(_monitor, work_area)| work_area)
}

/// Middle of the work area; a window larger than it starts at its top left.
fn centered_position(work_area: (f64, f64, f64, f64), size: (f64, f64)) -> (f64, f64) {
    let (left, top, right, bottom) = work_area;
    (
        left + ((right - left - size.0) / 2.0).max(0.0),
        top + ((bottom - top - size.1) / 2.0).max(0.0),
    )
}

/// An `(x, y, width, height)` rectangle in points.
type CardRect = (f64, f64, f64, f64);

fn cards_overlap(a: CardRect, b: CardRect) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Left edges to the right and to the left of the main window that keep a
/// card of `width` inside the work area, preferred side first.
fn beside_main(
    work_area: (f64, f64, f64, f64),
    main: CardRect,
    width: f64,
) -> impl Iterator<Item = f64> {
    let right = main.0 + main.2 + BESIDE_GAP;
    let left = main.0 - BESIDE_GAP - width;
    [
        (right + width <= work_area.2 - WORK_AREA_MARGIN).then_some(right),
        (left >= work_area.0 + WORK_AREA_MARGIN).then_some(left),
    ]
    .into_iter()
    .flatten()
}

/// Keep a card of `height` that wants to start at `top` in the work area.
fn clamp_card_top(work_area: (f64, f64, f64, f64), top: f64, height: f64) -> f64 {
    let highest = work_area.1 + WORK_AREA_MARGIN;
    let lowest = (work_area.3 - WORK_AREA_MARGIN - height).max(highest);
    top.clamp(highest, lowest)
}

/// Top left corner of the menu card beside the open main window: right side
/// first, bottom edges aligned because the pointer comes from the taskbar. None
/// when the menu fits on neither side.
fn menu_beside_main(
    work_area: (f64, f64, f64, f64),
    main: CardRect,
    size: (f64, f64),
) -> Option<(f64, f64)> {
    let y = clamp_card_top(work_area, main.1 + main.3 - size.1, size.1);
    beside_main(work_area, main, size.0).next().map(|x| (x, y))
}

/// Top left corner of the menu card while the hover popup stays open: beside
/// the popup, left side first because the tray is at the right end of the
/// taskbar, bottom edges aligned. When that would cover the main window, the
/// menu goes beside the main window but above the popup. Never over the popup
/// unless the work area has no other place.
fn menu_beside_popup(
    work_area: (f64, f64, f64, f64),
    popup: CardRect,
    main: Option<CardRect>,
    size: (f64, f64),
) -> Option<(f64, f64)> {
    let fits = |x: f64| {
        x >= work_area.0 + WORK_AREA_MARGIN && x + size.0 <= work_area.2 - WORK_AREA_MARGIN
    };
    let bottom_aligned = clamp_card_top(work_area, popup.1 + popup.3 - size.1, size.1);
    let above_popup = popup.1 - POPUP_MENU_GAP - size.1;
    let mut places = vec![
        (popup.0 - POPUP_MENU_GAP - size.0, bottom_aligned),
        (popup.0 + popup.2 + POPUP_MENU_GAP, bottom_aligned),
    ];
    if let Some(main) = main {
        let y = (main.1 + main.3 - size.1).min(above_popup);
        places.extend(
            beside_main(work_area, main, size.0).map(|x| (x, clamp_card_top(work_area, y, size.1))),
        );
    }
    places.push((
        popup.0 + popup.2 - size.0,
        clamp_card_top(work_area, above_popup, size.1),
    ));
    places.retain(|place| fits(place.0));

    let clear = |place: &(f64, f64), other: Option<CardRect>| {
        other.is_none_or(|other| !cards_overlap((place.0, place.1, size.0, size.1), other))
    };
    places.retain(|place| clear(place, Some(popup)));
    places
        .iter()
        .find(|place| clear(place, main))
        .or_else(|| places.first())
        .copied()
}

/// Results of the update worker threads.
enum UpdateEvent {
    Checked(
        u64,
        std::result::Result<Option<update::Update>, UpdateError>,
    ),
    Downloaded(u64, std::result::Result<update::Staged, UpdateError>),
    /// The new version runs and waits for this process to exit, or did not
    /// start and the old one is in place again.
    Replaced(std::result::Result<(), UpdateError>),
}

/// Work area of the main window's monitor and the place of the window there, in
/// points.
struct MainHome {
    work_area: (f64, f64, f64, f64),
    /// None as long as the user has not moved it.
    corner: Option<(f64, f64)>,
    size: (f64, f64),
}

impl MainHome {
    fn position(&self) -> (f64, f64) {
        self.corner
            .unwrap_or_else(|| centered_position(self.work_area, self.size))
    }
}

struct App {
    settings: Settings,
    settings_path: PathBuf,
    settings_modified: Option<SystemTime>,
    settings_warning: Option<String>,
    cache_path: PathBuf,
    log_path: PathBuf,
    snapshot: Option<WeatherSnapshot>,
    last_error: Option<String>,
    updates_folder: PathBuf,
    updater: Arc<Mutex<Updater>>,
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,
    started: Instant,
    /// The weather was loaded since the start, so the network works.
    online: bool,
    update_cleanup_started: bool,
    refresh_rx: Receiver<(u64, Result<WeatherSnapshot>, Option<String>)>,
    refresh_tx: Sender<(u64, Result<WeatherSnapshot>, Option<String>)>,
    /// The request whose answer will be shown. The others only fill the caches.
    refresh_generation: u64,
    /// Number of the last request.
    refresh_count: u64,
    /// All requests without an answer, also those for cities shown before.
    refreshes: Vec<RunningRefresh>,
    /// Weather of the saved cities that are not shown, by their cache file, so
    /// that going to one of them does not wait for the disk.
    known_weather: HashMap<PathBuf, WeatherSnapshot>,
    caches_rx: Receiver<(PathBuf, WeatherSnapshot)>,
    caches_tx: Sender<(PathBuf, WeatherSnapshot)>,
    refresh_in_flight: bool,
    refresh_pending: bool,
    last_refresh_attempt: Option<Instant>,
    last_settings_check: Instant,
    command_rx: Receiver<AppCommand>,
    command_tx: Sender<AppCommand>,
    taskbar_light_theme: bool,
    last_taskbar_theme_check: Instant,
    /// Last theme choice applied (saved, or the Settings draft while it is
    /// open) and the effective appearance it produced. Compared each frame
    /// so a draft click previews at once, while Windows itself is only
    /// re-read once a second for System mode and accent changes.
    applied_theme_choice: String,
    applied_appearance: (bool, Option<egui::Color32>, Option<egui::Color32>),
    last_appearance_check: Instant,
    context_menu_open: Arc<AtomicBool>,
    popup_with_menu: PopupWithMenu,
    /// When the popup of a long press opened, in `monotonic_ms`.
    popup_held_at: u64,
    /// When Esc closed it: the same key press must not close the main window.
    popup_escaped: Option<Instant>,
    /// Physical places of the open hover popup and menu, fixed while open.
    hourly_popup_rect: Option<[f64; 4]>,
    context_menu_rect: Option<[f64; 4]>,
    context_menu_has_focus: Arc<AtomicBool>,
    context_menu_open_tick_ms: Arc<AtomicU64>,
    context_menu_was_open: bool,
    last_left_click_sequence: u64,
    about_open: Arc<AtomicBool>,
    about_position: Option<egui::Pos2>,
    about_focus_pending: bool,
    /// Top left corner of the open main window, in points, and its size.
    main_position: (f64, f64),
    main_size: (f64, f64),
    /// Where the user left the main window. Maximizing does not change it.
    main_place: BoardPlace,
    place_path: PathBuf,
    /// The board fills the work area. It stays so when it is hidden and shown
    /// again, but not after a restart.
    maximized: bool,
    /// Rounding of the open main window.
    main_radius: f64,
    /// The window is on its way to `main_position`, `main_size` and
    /// `main_radius`, in this order.
    main_glide: Option<motion::Glide<5>>,
    /// Frame timing of the running glide: start, frames, last, worst gap.
    main_glide_stats: Option<(f64, u32, f64, f64)>,
    /// The open city dropdown: `[x, y, width, height]` in points and when it
    /// was opened.
    city_menu: Option<([f32; 4], u64)>,
    settings_action_rx: Receiver<SettingsAction>,
    settings_event_tx: Sender<SettingsEvent>,
    settings_event_rx: Receiver<SettingsEvent>,
    names_tx: Sender<(SavedCity, Result<Option<weather::LocalNames>>)>,
    names_rx: Receiver<(SavedCity, Result<Option<weather::LocalNames>>)>,
    names_running: bool,
    /// Cities looked up without success, and when to try again after an error.
    names_tried: Vec<(SavedCity, Option<Instant>)>,
    /// The weather window is open, also while it is minimized.
    visible: bool,
    minimized: bool,
    visible_since: Instant,
    status_message: String,
    /// Open tool panel of the circle board. Never saved.
    tools: board::BoardState,
    /// What is being edited in its Settings and Cities panels.
    board_editors: board::BoardEditors,
}

/// A request for the weather that has no answer yet.
struct RunningRefresh {
    generation: u64,
    /// What it was asked with.
    settings: Settings,
    started: Instant,
}

impl RunningRefresh {
    /// Longer than any request takes.
    const LIMIT: Duration = Duration::from_secs(60);

    /// Whether its answer is what these settings would ask for as well.
    fn answers(&self, settings: &Settings) -> bool {
        let asked = |settings: &Settings| {
            (
                settings.shown_city(),
                settings.temperature_unit.clone(),
                settings.language.clone(),
            )
        };
        self.started.elapsed() < Self::LIMIT && asked(&self.settings) == asked(settings)
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, paths: AppPaths) -> Self {
        install_vietnamese_fonts(&cc.egui_ctx, &paths.log);
        let settings_load = Settings::load(&paths.settings);
        let settings = settings_load.settings;
        let mut settings_modified = settings_load.modified;
        if settings_load.migrated {
            // All old values stay; only the list is added.
            match save_settings_file(&paths.settings, &settings) {
                Ok(()) => {
                    append_log(&paths.log, "settings: saved city moved into the city list");
                    settings_modified = fs::metadata(&paths.settings)
                        .and_then(|meta| meta.modified())
                        .ok();
                }
                Err(error) => append_log(
                    &paths.log,
                    &format!("settings: could not write the city list: {error:#}"),
                ),
            }
        }
        let mut app = Self::assemble(paths, settings, settings_modified, settings_load.warning);
        set_ui_appearance(
            app.applied_appearance.0,
            app.applied_appearance.1,
            app.applied_appearance.2,
        );
        set_tray_look(tray_look(
            &app.settings,
            app.snapshot.as_ref(),
            false,
            app.taskbar_light_theme,
        ));
        spawn_tray_icon(
            cc.egui_ctx.clone(),
            app.command_tx.clone(),
            app.log_path.clone(),
        );
        spawn_wake_pump(cc.egui_ctx.clone());
        spawn_left_click_hook(app.log_path.clone());
        // Deliberately do not hide the root viewport. It is a 1x1 off-screen
        // host while the flyout is closed; hiding it can stop App::update(),
        // which then removes deferred child viewports and strands widget
        // commands in the queue.
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Visible(true));
        cc.egui_ctx
            .request_repaint_after(Duration::from_millis(250));

        // Do not wait for the first update(): a hidden eframe window may not
        // produce one promptly.
        append_log(
            &app.log_path,
            "app startup: host window active; flyout initially closed",
        );
        app.start_refresh(&cc.egui_ctx);
        app.read_caches();
        app
    }

    /// Get the weather of all saved cities ready.
    fn read_caches(&self) {
        let cities = self.settings.cities.iter();
        let paths: Vec<_> = cities
            .map(|city| city_cache_path(&self.cache_path, city))
            .collect();
        let tx = self.caches_tx.clone();
        std::thread::spawn(move || {
            for path in paths {
                if let Some(weather) = load_cache(&path) {
                    let _ = tx.send((path, weather));
                }
            }
        });
    }

    /// The state at the start, without the tray icon, threads and network.
    fn assemble(
        paths: AppPaths,
        settings: Settings,
        settings_modified: Option<SystemTime>,
        settings_warning: Option<String>,
    ) -> Self {
        let snapshot = load_city_cache(&paths.cache, &settings);
        let (refresh_tx, refresh_rx) = mpsc::channel();
        let (command_tx, command_rx) = mpsc::channel();
        let (settings_action_tx, settings_action_rx) = mpsc::channel();
        let (settings_event_tx, settings_event_rx) = mpsc::channel();
        let (names_tx, names_rx) = mpsc::channel();
        let (caches_tx, caches_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let taskbar_light_theme = taskbar_uses_light_theme().unwrap_or(false);
        let (accent, accent_inactive) = windows_accent_colors();
        let applied_appearance = (theme_is_light(&settings.theme), accent, accent_inactive);
        let applied_theme_choice = settings.theme.clone();
        let status_message = if snapshot.is_some() {
            tr(
                &settings.language,
                "Đang hiện dữ liệu đã lưu; đang làm mới...",
                "Showing cached weather; refreshing...",
            )
            .into()
        } else if settings.has_location() {
            tr(
                &settings.language,
                "Đang tải thời tiết...",
                "Loading weather...",
            )
            .into()
        } else {
            tray_status(&settings, false).into()
        };

        Self {
            settings,
            settings_path: paths.settings,
            settings_modified,
            settings_warning,
            cache_path: paths.cache,
            log_path: paths.log,
            snapshot,
            last_error: None,
            updates_folder: paths.updates,
            updater: Arc::default(),
            update_tx,
            update_rx,
            started: Instant::now(),
            online: false,
            update_cleanup_started: false,
            refresh_rx,
            refresh_tx,
            refresh_generation: 0,
            refresh_count: 0,
            refreshes: Vec::new(),
            known_weather: HashMap::new(),
            caches_rx,
            caches_tx,
            refresh_in_flight: false,
            refresh_pending: false,
            last_refresh_attempt: None,
            last_settings_check: Instant::now(),
            command_rx,
            command_tx,
            taskbar_light_theme,
            last_taskbar_theme_check: Instant::now(),
            applied_theme_choice,
            applied_appearance,
            last_appearance_check: Instant::now(),
            context_menu_open: Arc::new(AtomicBool::new(false)),
            popup_with_menu: PopupWithMenu::default(),
            popup_held_at: 0,
            popup_escaped: None,
            hourly_popup_rect: None,
            context_menu_rect: None,
            context_menu_has_focus: Arc::new(AtomicBool::new(false)),
            context_menu_open_tick_ms: Arc::new(AtomicU64::new(0)),
            context_menu_was_open: false,
            last_left_click_sequence: LEFT_CLICK_SEQUENCE.load(Ordering::SeqCst),
            about_open: Arc::new(AtomicBool::new(false)),
            about_position: None,
            about_focus_pending: false,
            main_position: (0.0, 0.0),
            main_size: (WINDOW_WIDTH as f64, WINDOW_HEIGHT as f64),
            main_place: BoardPlace::load(&paths.place),
            place_path: paths.place,
            maximized: false,
            main_radius: board_radius(false) as f64,
            main_glide: None,
            main_glide_stats: None,
            city_menu: None,
            board_editors: board::BoardEditors::new(settings_action_tx),
            settings_action_rx,
            settings_event_tx,
            settings_event_rx,
            names_tx,
            names_rx,
            names_running: false,
            names_tried: Vec::new(),
            visible: false,
            minimized: false,
            visible_since: Instant::now(),
            status_message,
            tools: board::BoardState::default(),
        }
    }

    fn start_refresh(&mut self, ctx: &egui::Context) {
        if !self.settings.has_location() {
            self.last_refresh_attempt = Some(Instant::now());
            self.status_message = tray_status(&self.settings, false).into();
            return;
        }
        if self.refresh_in_flight {
            self.refresh_pending = true;
            self.status_message = tr(
                &self.settings.language,
                "Đang làm mới; lượt tiếp theo đã xếp hàng.",
                "Refresh already running; another is queued.",
            )
            .into();
            return;
        }

        self.refresh_count = self.refresh_count.wrapping_add(1);
        let generation = self.refresh_count;
        self.refreshes.push(RunningRefresh {
            generation,
            settings: self.settings.clone(),
            started: Instant::now(),
        });
        self.await_refresh(generation);

        let settings = self.settings.clone();
        let tx = self.refresh_tx.clone();
        let repaint_ctx = ctx.clone();
        let cache_path = city_cache_path(&self.cache_path, &settings.shown_city());
        let log_path = self.log_path.clone();
        append_log(
            &log_path,
            &format!("refresh #{generation} started for '{}'", settings.city),
        );
        if cfg!(test) {
            // Tests do not use the network.
            return;
        }
        std::thread::spawn(move || {
            let result = weather::fetch_location(
                &settings.city,
                &settings.country,
                settings.latitude,
                settings.longitude,
                &settings.timezone,
                &settings.temperature_unit,
                &settings.language,
            );
            // Save the cache here, not in update(): a hidden eframe window
            // may not produce a frame, and the cache/log are the evidence
            // that separates a fetch failure from a sleeping UI.
            let cache_error = match &result {
                Ok(snapshot) => match save_cache(&cache_path, snapshot) {
                    Ok(()) => {
                        append_log(
                            &log_path,
                            &format!(
                                "refresh #{generation} ok: {} {:.1} degrees, cache saved",
                                snapshot.city, snapshot.current_temperature
                            ),
                        );
                        None
                    }
                    Err(error) => {
                        append_log(
                            &log_path,
                            &format!("refresh #{generation} ok but cache save failed: {error:#}"),
                        );
                        Some(format!("{error:#}"))
                    }
                },
                Err(error) => {
                    append_log(
                        &log_path,
                        &format!("refresh #{generation} failed: {error:#}"),
                    );
                    None
                }
            };
            let _ = tx.send((generation, result, cache_error));
            repaint_ctx.request_repaint();
            wake_app_window();
        });
    }

    /// Show the answer of this request once it is there.
    fn await_refresh(&mut self, generation: u64) {
        self.refresh_generation = generation;
        self.refresh_in_flight = true;
        self.last_refresh_attempt = Some(Instant::now());
        self.status_message = if self.snapshot.is_some() {
            tr(&self.settings.language, "Đang làm mới...", "Refreshing...").into()
        } else {
            tr(
                &self.settings.language,
                "Đang tải thời tiết...",
                "Loading weather...",
            )
            .into()
        };
        self.last_error = None;
    }

    fn reload_settings_if_changed(&mut self, ctx: &egui::Context) {
        let modified = fs::metadata(&self.settings_path)
            .and_then(|meta| meta.modified())
            .ok();
        if modified == self.settings_modified {
            return;
        }

        let load = Settings::load(&self.settings_path);
        self.settings_modified = load.modified;
        self.settings_warning = load.warning;

        if load.settings != self.settings {
            append_log(&self.log_path, "settings file changed; refreshing");
            self.apply_settings(ctx, load.settings);
        }
    }

    /// Switch to new settings: show what is cached for their city and load
    /// its weather. Nothing of the previous city stays on screen.
    fn apply_settings(&mut self, ctx: &egui::Context, settings: Settings) {
        let cache = |settings: &Settings| city_cache_path(&self.cache_path, &settings.shown_city());
        let (before, now) = (cache(&self.settings), cache(&settings));
        self.settings = settings;
        if let Some(weather) = self.snapshot.take() {
            self.known_weather.insert(before, weather);
        }
        self.snapshot = self
            .known_weather
            .remove(&now)
            .filter(|snapshot| self.settings.matches_snapshot(snapshot))
            .or_else(|| load_city_cache(&self.cache_path, &self.settings));
        let cities = &self.settings.cities;
        self.known_weather.retain(|path, _| {
            let mut saved = cities
                .iter()
                .map(|city| city_cache_path(&self.cache_path, city));
            saved.any(|saved| saved == *path)
        });
        self.last_error = None;
        // A running request may be for the previous city. It still fills that
        // city's cache, but its result is not shown here.
        self.refresh_count = self.refresh_count.wrapping_add(1);
        self.refresh_generation = self.refresh_count;
        self.refresh_in_flight = false;
        self.refresh_pending = false;
        let running = self
            .refreshes
            .iter()
            .find(|running| running.answers(&self.settings))
            .map(|running| running.generation);
        match running {
            // Back at a city whose weather is still on its way.
            Some(generation) => self.await_refresh(generation),
            None => self.start_refresh(ctx),
        }
        ctx.request_repaint();
    }

    /// Show another saved city everywhere and remember the choice.
    fn select_city(&mut self, ctx: &egui::Context, city: &SavedCity) {
        let mut list = self.settings.city_list();
        let before = list.active;
        if !list.select(city) || list.active == before {
            return;
        }
        // Open Settings must not switch back when they are saved.
        self.board_editors.settings.draft.list.select(city);
        let mut settings = self.settings.clone();
        settings.set_city_list(list);
        append_log(&self.log_path, &format!("city selected: '{}'", city.city));
        self.settings_warning = save_settings_file(&self.settings_path, &settings)
            .err()
            .map(|error| {
                append_log(&self.log_path, &format!("settings not saved: {error:#}"));
                format!(
                    "{}: {error:#}",
                    tr(
                        &settings.language,
                        "Không lưu được thành phố đã chọn",
                        "Could not save the selected city"
                    )
                )
            });
        self.settings_modified = fs::metadata(&self.settings_path)
            .and_then(|metadata| metadata.modified())
            .ok();
        self.apply_settings(ctx, settings);
    }

    /// Find the Vietnamese and English names of saved cities that lack them,
    /// one city at a time.
    fn process_place_names(&mut self, ctx: &egui::Context) {
        while let Ok((city, result)) = self.names_rx.try_recv() {
            self.names_running = false;
            self.names_tried.retain(|(tried, _)| !tried.is_entry(&city));
            // Found names are kept with the city; one that is removed and added
            // again is looked up again.
            if !matches!(result, Ok(Some(_))) {
                let retry = result.is_err().then(|| Instant::now() + NAMES_RETRY);
                self.names_tried.push((city.clone(), retry));
            }
            match result {
                Ok(Some(names)) => self.store_place_names(ctx, &city, &names),
                Ok(None) => append_log(
                    &self.log_path,
                    &format!("no other names known for '{}'", city.city),
                ),
                Err(error) => append_log(
                    &self.log_path,
                    &format!("names of '{}' not found: {error:#}", city.city),
                ),
            }
        }
        if self.names_running {
            return;
        }
        let missing = {
            let editor = &self.board_editors.settings;
            let draft: &[SavedCity] = if editor.open {
                &editor.draft.list.cities
            } else {
                &[]
            };
            self.settings
                .cities
                .iter()
                .chain(draft)
                .find(|city| {
                    let waits = self.names_tried.iter().any(|(tried, retry)| {
                        tried.is_entry(city) && retry.is_none_or(|at| at > Instant::now())
                    });
                    city.names.is_none() && city.city != UNNAMED_LOCATION && !waits
                })
                .cloned()
        };
        let Some(city) = missing else {
            return;
        };
        self.names_running = true;
        let tx = self.names_tx.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let key = place_key(&city.city);
            let result =
                weather::find_local_names(city.place_id, &city.city, city.coordinates(), |name| {
                    place_key(name) == key
                });
            let _ = tx.send((city, result));
            repaint_ctx.request_repaint();
            wake_app_window();
        });
    }

    /// Names change only what is displayed, so the weather is not reloaded.
    fn store_place_names(
        &mut self,
        ctx: &egui::Context,
        city: &SavedCity,
        names: &weather::LocalNames,
    ) {
        let store = |cities: &mut [SavedCity]| {
            let entry = cities.iter_mut().find(|entry| entry.is_entry(city));
            entry.map(|entry| entry.set_names(names.clone())).is_some()
        };
        store(&mut self.board_editors.settings.draft.list.cities);
        // Do not write over a file that was just edited by hand.
        self.reload_settings_if_changed(ctx);
        if store(&mut self.settings.cities) {
            if let Err(error) = save_settings_file(&self.settings_path, &self.settings) {
                append_log(&self.log_path, &format!("settings not saved: {error:#}"));
            }
            self.settings_modified = fs::metadata(&self.settings_path)
                .and_then(|metadata| metadata.modified())
                .ok();
        }
        ctx.request_repaint();
    }

    fn close_city_menu(&mut self, ctx: &egui::Context) {
        if self.city_menu.take().is_some() {
            ctx.request_repaint();
        }
    }

    /// The dropdown stays inside the main window, just below its header.
    fn toggle_city_menu(&mut self, ctx: &egui::Context) {
        if self.city_menu.is_some() {
            self.close_city_menu(ctx);
        } else if self.settings.cities.is_empty() && !self.saved_as_classic() {
            self.tools.panel = Some(Tool::Cities);
            ctx.request_repaint();
        } else if self.settings.cities.is_empty() {
            self.open_settings(ctx);
        } else {
            let rect = city_menu_rect(
                self.main_home(ctx).work_area,
                self.main_position,
                self.main_size,
                self.settings.cities.len(),
            );
            self.city_menu = Some((rect, monotonic_ms().max(1)));
            ctx.request_repaint();
        }
    }

    fn process_commands(&mut self, ctx: &egui::Context) {
        while let Ok(command) = self.command_rx.try_recv() {
            match command {
                AppCommand::TrayClick => {
                    // The foreground state was noted before this click made
                    // the taskbar/tray window foreground; see
                    // `note_foreground_window`.
                    let action =
                        tray_click_action(self.main_on_screen(), weather_window_is_foreground());
                    append_log(
                        &self.log_path,
                        &format!(
                            "tray icon left click; {} weather window",
                            match action {
                                TrayClickAction::Open => "opening",
                                TrayClickAction::Raise => "raising",
                                TrayClickAction::Close => "closing",
                            }
                        ),
                    );
                    self.close_context_menu(ctx);
                    self.popup_with_menu.release();
                    match action {
                        TrayClickAction::Open => self.set_window_visible(ctx, true),
                        TrayClickAction::Raise => self.raise_weather_window(ctx),
                        TrayClickAction::Close => self.set_window_visible(ctx, false),
                    }
                }
                AppCommand::TrayHold => {
                    append_log(&self.log_path, "tray icon long press; hourly popup opened");
                    if self.context_menu_open.load(Ordering::SeqCst) {
                        self.close_context_menu(ctx);
                    }
                    self.popup_with_menu.hold();
                    self.popup_held_at = monotonic_ms();
                }
                AppCommand::TrayHoldEscape => self.escape_popup(),
                AppCommand::TrayMenu => {
                    self.sync_popup_with_menu();
                    let hovered = TRAY.hovered.load(Ordering::SeqCst);
                    if !self.popup_with_menu.right_click(hovered) {
                        append_log(&self.log_path, "tray icon right click; context menu closed");
                        self.close_context_menu(ctx);
                        continue;
                    }
                    append_log(&self.log_path, "tray icon right click; context menu opened");
                    self.close_city_menu(ctx);
                    self.context_menu_open.store(true, Ordering::SeqCst);
                    self.context_menu_has_focus.store(false, Ordering::SeqCst);
                    self.context_menu_open_tick_ms
                        .store(monotonic_ms(), Ordering::SeqCst);
                    // Focus it again even when it was already open.
                    self.context_menu_was_open = false;
                    self.context_menu_rect = None;
                }
                AppCommand::Refresh => {
                    self.reload_settings_if_changed(ctx);
                    self.start_refresh(ctx);
                }
                AppCommand::OpenSettings => self.open_settings(ctx),
                AppCommand::OpenAbout => self.open_about(ctx),
                AppCommand::CheckUpdates => {
                    self.open_about(ctx);
                    // A version already found is shown as it is.
                    if self.updater().waiting().is_none() {
                        self.check_for_updates(true);
                    }
                }
                AppCommand::Update(action) => self.update_action(ctx, action),
                AppCommand::SelectCity(city) => {
                    self.close_city_menu(ctx);
                    self.select_city(ctx, &city);
                }
                AppCommand::CloseCityMenu => self.close_city_menu(ctx),
            }
        }
    }

    fn escape_popup(&mut self) {
        if self.popup_with_menu.release() {
            append_log(&self.log_path, "Esc; closing hourly popup");
            self.popup_escaped = Some(Instant::now());
        }
    }

    /// The city dropdown is topmost but the main window is not: switching
    /// apps without a click (Alt+Tab) would leave it over the other app.
    fn close_city_menu_behind_other_app(&mut self, ctx: &egui::Context) {
        if self.city_menu.is_some() && current_foreground_note() == ForegroundNote::Other {
            self.close_city_menu(ctx);
        }
    }

    fn close_context_menu(&self, ctx: &egui::Context) {
        self.context_menu_open.store(false, Ordering::SeqCst);
        self.context_menu_has_focus.store(false, Ordering::SeqCst);
        self.context_menu_open_tick_ms.store(0, Ordering::SeqCst);
        ctx.send_viewport_cmd_to(
            context_menu_viewport_id(),
            egui::ViewportCommand::Visible(false),
        );
    }

    /// Close the context menu or the city dropdown after a click outside it.
    /// The weather window and Settings stay open whatever is clicked.
    fn process_outside_left_click(&mut self, ctx: &egui::Context) {
        let sequence = LEFT_CLICK_SEQUENCE.load(Ordering::SeqCst);
        if sequence == self.last_left_click_sequence {
            return;
        }
        self.last_left_click_sequence = sequence;
        let point = (
            LEFT_CLICK_X.load(Ordering::SeqCst),
            LEFT_CLICK_Y.load(Ordering::SeqCst),
        );
        // The main window handles clicks on itself, see `weather_panel`.
        if let Some((_, opened)) = self.city_menu {
            let inside = [CITY_MENU_TITLE, WINDOW_TITLE]
                .into_iter()
                .filter_map(visible_window_rect_by_title)
                .any(|rect| point_in_rect(point, rect));
            if outside_click_closes_menu(
                LEFT_CLICK_TICK_MS.load(Ordering::SeqCst),
                Some(opened),
                inside,
            ) {
                self.close_city_menu(ctx);
            }
        }
        if self.popup_with_menu.held {
            let inside = visible_window_rect_by_title(HOURLY_POPUP_TITLE)
                .into_iter()
                .chain(tray_icon_rect())
                .chain([tray_anchor()])
                .any(|rect| point_in_rect(point, rect));
            if outside_click_closes_menu(
                LEFT_CLICK_TICK_MS.load(Ordering::SeqCst),
                Some(self.popup_held_at),
                inside,
            ) {
                append_log(&self.log_path, "outside left click; closing hourly popup");
                self.popup_with_menu.release();
            }
        }
        if !self.context_menu_open.load(Ordering::SeqCst) {
            return;
        }

        // The menu handles its own items, the hover popup belongs to it, and
        // the tray icon toggles by itself.
        let inside_window = |title| {
            visible_window_rect_by_title(title).is_some_and(|rect| point_in_rect(point, rect))
        };
        let inside_menu_area = inside_window(CONTEXT_MENU_TITLE)
            || (self.hourly_popup_open() && inside_window(HOURLY_POPUP_TITLE))
            || tray_icon_rect().is_some_and(|rect| point_in_rect(point, rect))
            || point_in_rect(point, tray_anchor());
        // The menu may have closed itself meanwhile, which clears its time.
        let opened = match self.context_menu_open_tick_ms.load(Ordering::SeqCst) {
            0 => None,
            tick => Some(tick),
        };
        if outside_click_closes_menu(
            LEFT_CLICK_TICK_MS.load(Ordering::SeqCst),
            opened,
            inside_menu_area,
        ) {
            append_log(&self.log_path, "outside left click; closing context menu");
            self.close_context_menu(ctx);
            ctx.request_repaint();
        }
    }

    /// Work area, in points, of the monitor whose taskbar holds the icon.
    fn work_area_points(&self, ctx: &egui::Context) -> (f64, f64, f64, f64) {
        let anchor = tray_anchor();
        self.work_area_points_at(
            ctx,
            (anchor.0 + anchor.2) / 2.0,
            (anchor.1 + anchor.3) / 2.0,
        )
    }

    /// Take over the place and the size the user gave the main window.
    fn process_main_drag(&mut self, ctx: &egui::Context) {
        if MAIN_IN_HAND.load(Ordering::SeqCst) {
            // It would stay behind.
            self.close_city_menu(ctx);
        }
        let dropped = MAIN_DROPPED_AT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some((rect, sized)) = dropped {
            self.main_dropped(ctx, rect, sized);
        }
    }

    fn main_dropped(&mut self, ctx: &egui::Context, rect: [i32; 4], sized: bool) {
        if self.maximized {
            return;
        }
        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        let [left, top, right, bottom] = rect.map(f64::from);
        self.main_place.corner = Some((left, top));
        self.main_position = (left / pixels_per_point, top / pixels_per_point);
        if sized {
            self.main_size = (
                (right - left) / pixels_per_point,
                (bottom - top) / pixels_per_point,
            );
            self.main_place.size = Some(self.main_size);
        }
        append_log(
            &self.log_path,
            &format!(
                "weather window dragged to {left}, {top}; size {} x {} points",
                self.main_size.0.round(),
                self.main_size.1.round()
            ),
        );
        if let Err(error) = self.main_place.save(&self.place_path) {
            append_log(
                &self.log_path,
                &format!("window place not saved: {error:#}"),
            );
        }
    }

    /// Where the main window belongs. Fitted to the work area again each time,
    /// because the taskbar, resolution or monitors may have changed since.
    fn main_home(&self, ctx: &egui::Context) -> MainHome {
        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        let place = self.main_place;
        let work_area = match place.corner {
            Some((x, y)) => {
                let (width, height) = place
                    .size
                    .unwrap_or((WINDOW_WIDTH as f64, WINDOW_HEIGHT as f64));
                self.work_area_points_at(
                    ctx,
                    x + width * pixels_per_point / 2.0,
                    y + height * pixels_per_point / 2.0,
                )
            }
            None => self.work_area_points(ctx),
        };
        if self.maximized {
            return MainHome {
                work_area,
                corner: Some((work_area.0, work_area.1)),
                size: (work_area.2 - work_area.0, work_area.3 - work_area.1),
            };
        }
        let size = board_size(work_area, place.size);
        let corner = place.corner.map(|(x, y)| {
            let corner = (x / pixels_per_point, y / pixels_per_point);
            clamp_to_area(work_area, corner, size)
        });
        MainHome {
            work_area,
            corner,
            size,
        }
    }

    /// Work area, in points, of the monitor nearest to a physical point.
    fn work_area_points_at(&self, ctx: &egui::Context, x: f64, y: f64) -> (f64, f64, f64, f64) {
        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        monitor_work_area_physical(x, y)
            .map(|(left, top, right, bottom)| {
                (
                    left / pixels_per_point,
                    top / pixels_per_point,
                    right / pixels_per_point,
                    bottom / pixels_per_point,
                )
            })
            .unwrap_or((0.0, 0.0, 1920.0, 1040.0))
    }

    /// Move and size the open main window, but only when that changes anything.
    /// It glides there, also when it is still on the way to another place.
    fn put_main_window(&mut self, ctx: &egui::Context, position: (f64, f64), size: (f64, f64)) {
        let radius = board_radius(self.maximized) as f64;
        if (self.main_position, self.main_size, self.main_radius) == (position, size, radius) {
            return;
        }
        self.close_city_menu(ctx);
        let now = ctx.input(|input| input.time);
        let from = self.main_shape(now);
        self.main_position = position;
        self.main_size = size;
        self.main_radius = radius;
        let seconds = if self.main_on_screen() && windows_animations_enabled() {
            motion::BOARD_SECONDS
        } else {
            0.0
        };
        let to = [position.0, position.1, size.0, size.1, radius];
        self.main_glide = Some(motion::Glide::new(from, to, now, seconds));
        self.step_main_window(ctx);
    }

    /// Left, top, width, height and rounding of the board at this moment.
    fn main_shape(&self, now: f64) -> [f64; 5] {
        let ((left, top), (width, height)) = (self.main_position, self.main_size);
        self.main_glide
            .map_or([left, top, width, height, self.main_radius], |glide| {
                glide.at(now)
            })
    }

    /// Where the board is drawn in its window, and its rounding. While it glides
    /// the window has room for the largest size on the way, and what the board
    /// does not cover is clear. So each frame shows the board in exactly the
    /// size it was laid out for, and the window only has to move along.
    fn main_card(&self, ctx: &egui::Context) -> (egui::Rect, f32) {
        let window = ctx.viewport_rect();
        let [_, _, width, height, radius] = self.main_shape(ctx.input(|input| input.time));
        if self.main_glide.is_none() {
            return (window, radius as f32);
        }
        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        let whole = |size: f64| ((size * pixels_per_point).round() / pixels_per_point) as f32;
        let size = egui::vec2(whole(width), whole(height)).min(window.size());
        (egui::Rect::from_min_size(window.min, size), radius as f32)
    }

    /// The next step of a gliding main window, in the frame that draws it.
    fn step_main_window(&mut self, ctx: &egui::Context) {
        // A minimized window finishes its way when it comes back.
        let Some(glide) = self.main_glide.filter(|_| self.main_on_screen()) else {
            return;
        };
        let now = ctx.input(|input| input.time);
        match &mut self.main_glide_stats {
            Some((_, frames, last, worst)) => {
                *frames += 1;
                *worst = worst.max(now - *last);
                *last = now;
            }
            None => self.main_glide_stats = Some((now, 1, now, 0.0)),
        }
        let done = glide.done(now);
        if !done {
            ctx.request_repaint();
            if input_is_waiting() {
                // Steps are handled before clicks and keys: let those pass.
                return;
            }
        }
        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        let [left, top, width, height] =
            std::array::from_fn(|index| (glide.at(now)[index] * pixels_per_point).round() as i32);
        let room = |index: usize| {
            let size = if done {
                glide.at(now)[index]
            } else {
                glide.largest(index)
            };
            (size * pixels_per_point).round() as i32
        };
        put_main_window_at([left, top, left + room(2), top + room(3)], [width, height]);
        if done {
            if let Some((start, frames, _, worst)) = self.main_glide_stats.take() {
                append_log(
                    &self.log_path,
                    &format!(
                        "window glide: {frames} frames in {:.0} ms, worst gap {:.0} ms, circle={}",
                        (now - start) * 1000.0,
                        worst * 1000.0,
                        self.circle_board()
                    ),
                );
            }
            self.main_glide = None;
        }
    }

    /// Forget a running transition, for a window that is placed otherwise.
    fn stop_main_window(&mut self) {
        self.main_glide = None;
        self.main_radius = board_radius(self.maximized) as f64;
        MAIN_PLACE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        MAIN_CARD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }

    /// Put the open main window where it belongs.
    fn recenter_main_window(&mut self, ctx: &egui::Context) {
        let home = self.main_home(ctx);
        self.put_main_window(ctx, home.position(), home.size);
    }

    /// Let the open board fill the work area, or bring it back to the size and
    /// place it had. The taskbar stays: its button and the tray icon still work.
    fn set_maximized(&mut self, ctx: &egui::Context, maximized: bool) {
        if self.maximized == maximized {
            return;
        }
        self.maximized = maximized;
        append_log(
            &self.log_path,
            if maximized {
                "weather window maximized"
            } else {
                "weather window restored"
            },
        );
        self.recenter_main_window(ctx);
    }

    /// Place of the hover popup in physical pixels. It must not move while
    /// open: the menu beside it was placed by it.
    fn place_hourly_popup(&mut self, pixels_per_point: f64) -> [f64; 4] {
        *self.hourly_popup_rect.get_or_insert_with(|| {
            tray_popup_rect(
                [HOURLY_POPUP_WIDTH, HOURLY_POPUP_HEIGHT],
                8.0,
                pixels_per_point,
            )
        })
    }

    /// Menu window `[x, y, width, height]` in physical pixels: beside the
    /// hover popup if that is showing, else beside the open main window,
    /// otherwise above the tray icon.
    fn place_context_menu(&mut self, ctx: &egui::Context, pixels_per_point: f64) -> [f64; 4] {
        let inset = CONTEXT_MENU_INSET as f64;
        let size = (CONTEXT_MENU_WIDTH as f64, CONTEXT_MENU_HEIGHT as f64);
        let card = (size.0 - inset * 2.0, size.1 - inset * 2.0);
        let work_area = self.work_area_points(ctx);
        let main_area = self.main_home(ctx).work_area;
        let main = self.main_on_screen().then_some((
            self.main_position.0,
            self.main_position.1,
            self.main_size.0,
            self.main_size.1,
        ));
        let place = if self.hourly_popup_open() {
            let [x, y, width, height] = self
                .place_hourly_popup(pixels_per_point)
                .map(|value| value / pixels_per_point);
            menu_beside_popup(work_area, (x, y, width, height), main, card)
        } else {
            main.and_then(|main| menu_beside_main(main_area, main, card))
        };
        if let Some((x, y)) = place {
            return [x - inset, y - inset, size.0, size.1]
                .map(|value| (value * pixels_per_point).round());
        }
        // The rim around the card already keeps it off the taskbar.
        tray_popup_rect(
            [CONTEXT_MENU_WIDTH, CONTEXT_MENU_HEIGHT],
            0.0,
            pixels_per_point,
        )
    }

    /// Settings are a part of the board in both styles. A closed board opens with
    /// them, in its first frame.
    fn open_settings(&mut self, ctx: &egui::Context) {
        self.close_city_menu(ctx);
        if self.main_on_screen() {
            self.raise_weather_window(ctx);
        } else {
            self.set_window_visible(ctx, true);
        }
        self.tools.panel = Some(Tool::Settings);
        ctx.request_repaint();
    }

    fn process_settings_actions(&mut self, ctx: &egui::Context) {
        while let Ok(action) = self.settings_action_rx.try_recv() {
            match action {
                SettingsAction::SearchCities {
                    place,
                    query,
                    generation,
                    language,
                } => {
                    let tx = self.settings_event_tx.clone();
                    let repaint_ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let result = weather::search_cities(&query, &language)
                            .map_err(|error| format!("{error:#}"));
                        let _ = tx.send(SettingsEvent::SearchFinished {
                            place,
                            generation,
                            result,
                        });
                        repaint_ctx.request_repaint();
                        wake_app_window();
                    });
                }
                SettingsAction::UseLocation {
                    place,
                    access,
                    language,
                } => {
                    let tx = self.settings_event_tx.clone();
                    let repaint_ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let result = weather::detect_current_location(access, &language)
                            .map_err(|error| format!("{error:#}"));
                        let _ = tx.send(SettingsEvent::LocationFinished { place, result });
                        repaint_ctx.request_repaint();
                        wake_app_window();
                    });
                }
                SettingsAction::Save(draft) => self.save_settings_draft(draft, ctx),
                SettingsAction::AddCity(city) => self.add_board_city(ctx, city, None),
                SettingsAction::RemoveCity(city) => self.remove_board_city(ctx, &city),
            }
        }
    }

    fn process_settings_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.settings_event_rx.try_recv() {
            match event {
                SettingsEvent::SearchFinished {
                    place,
                    generation,
                    result,
                } => self.edit(place, |editor| editor.search_finished(generation, result)),
                SettingsEvent::LocationFinished {
                    place,
                    result: Ok(location),
                } => {
                    // Without a city name, the status says why.
                    let note = (location.city == UNNAMED_LOCATION).then(|| location.status.clone());
                    let city = SavedCity::from_location(&location);
                    self.edit(place, |editor| editor.busy = None);
                    match place {
                        EditorPlace::Settings => {
                            self.edit(place, |editor| editor.add_city(city, note));
                        }
                        EditorPlace::Cities => self.add_board_city(ctx, city, note),
                    }
                }
                SettingsEvent::LocationFinished {
                    place,
                    result: Err(error),
                } => self.edit(place, |editor| editor.fail(error)),
            }
            ctx.request_repaint();
        }
    }

    /// The editor that searches for cities in `place`.
    fn edit(&mut self, place: EditorPlace, change: impl FnOnce(&mut SettingsEditor)) {
        match place {
            EditorPlace::Settings => change(&mut self.board_editors.settings),
            EditorPlace::Cities => change(&mut self.board_editors.cities),
        }
    }

    /// Save a changed city list at once and show its active city. When the
    /// file cannot be written, nothing changes and the Cities panel says so.
    fn store_city_list(&mut self, ctx: &egui::Context, list: CityList) -> bool {
        let (settings, warnings) =
            match save_city_list(&self.settings, list, &self.settings_path, &self.cache_path) {
                Ok(saved) => saved,
                Err(error) => {
                    append_log(&self.log_path, &format!("settings not saved: {error:#}"));
                    let status = format!(
                        "{}: {error:#}",
                        tr(
                            &self.settings.language,
                            "Không lưu được danh sách thành phố",
                            "Could not save the city list"
                        )
                    );
                    self.board_editors.cities.fail(status);
                    return false;
                }
            };
        self.settings_modified = fs::metadata(&self.settings_path)
            .and_then(|metadata| metadata.modified())
            .ok();
        self.settings_warning = join_warnings(warnings);
        if settings.shown_city() == self.settings.shown_city() {
            // The weather on screen stays as it is.
            self.settings = settings;
            ctx.request_repaint();
        } else {
            self.apply_settings(ctx, settings);
        }
        true
    }

    /// Add a city found in the Cities panel. It is only
    /// shown at once when it is the first one.
    fn add_board_city(&mut self, ctx: &egui::Context, city: SavedCity, note: Option<String>) {
        // Do not write over a file that was just edited by hand.
        self.reload_settings_if_changed(ctx);
        let mut list = self.settings.city_list();
        let mut added = list.add(city.clone());
        if added.is_ok() {
            if !self.store_city_list(ctx, list) {
                return;
            }
            append_log(&self.log_path, &format!("city added: '{}'", city.city));
            let cities = &self.settings.cities;
            let Some(index) = cities.iter().position(|saved| saved.same_place(&city)) else {
                // Unusable, so it was dropped when the settings were cleaned up.
                let status = tr(
                    &self.settings.language,
                    "Không dùng được vị trí này.",
                    "This place cannot be used.",
                );
                self.board_editors.cities.fail(status);
                return;
            };
            added = Ok(index);
        }
        let language = &self.settings.language;
        let next = if self.settings.cities.len() > 1 {
            tr(language, "Bấm tên để xem.", "Click it to show it.")
        } else {
            ""
        };
        let labels = city_labels(&self.settings.cities, language);
        self.board_editors
            .cities
            .report_added(labels, added, note, next);
        ctx.request_repaint();
    }

    fn remove_board_city(&mut self, ctx: &egui::Context, city: &SavedCity) {
        self.reload_settings_if_changed(ctx);
        let mut list = self.settings.city_list();
        let Some(index) = list.cities.iter().position(|saved| saved.is_entry(city)) else {
            return;
        };
        let label = city_labels(&list.cities, &self.settings.language).swap_remove(index);
        // The last city stays.
        if !list.remove(index) || !self.store_city_list(ctx, list) {
            return;
        }
        append_log(&self.log_path, &format!("city removed: '{}'", city.city));
        let editor = &mut self.board_editors.cities;
        editor.status = format!(
            "{} {label}.",
            tr(&self.settings.language, "Đã xoá", "Removed")
        );
        editor.status_is_error = false;
        ctx.request_repaint();
    }

    /// Prepare the editors of the panels when their panel opens, and drop unsaved
    /// settings when it closes. The classic board only has Settings.
    fn sync_board_editors(&mut self) {
        if !self.circle_board() {
            self.tools.panel = self.tools.panel.filter(|tool| *tool == Tool::Settings);
        }
        self.board_editors
            .sync(self.tools.panel, &self.settings, startup_enabled);
    }

    fn save_settings_draft(&mut self, mut draft: SettingsDraft, ctx: &egui::Context) {
        if !self.saved_as_classic() {
            // The circle has its cities in their own panel, saved already.
            draft.list = self.settings.city_list();
        }
        let needs_city = self.saved_as_classic() && draft.board_style == "classic";
        let result = (|| {
            if needs_city && draft.list.cities.is_empty() {
                anyhow::bail!(tr(
                    &draft.language,
                    "hãy thêm một thành phố trước",
                    "add a city first"
                )
                .to_string());
            }

            let mut settings = self.settings.clone();
            settings.set_city_list(draft.list.clone());
            settings.language = draft.language.clone();
            settings.temperature_unit = draft.temperature_unit.clone();
            settings.theme = draft.theme.clone();
            settings.board_style = draft.board_style.clone();
            let warnings = settings.normalize();
            if draft.start_with_windows != startup_enabled() {
                set_startup(draft.start_with_windows).context(tr(
                    &draft.language,
                    "không đổi được khởi động cùng Windows",
                    "could not change Start with Windows",
                ))?;
                append_log(
                    &self.log_path,
                    &format!(
                        "settings: Start with Windows {}",
                        if draft.start_with_windows {
                            "enabled"
                        } else {
                            "disabled"
                        }
                    ),
                );
            }
            save_settings_file(&self.settings_path, &settings)?;
            Ok::<_, anyhow::Error>((settings, warnings))
        })();

        match result {
            Ok((settings, warnings)) => {
                remove_unused_caches(&self.cache_path, &self.settings, &settings);
                self.settings_modified = fs::metadata(&self.settings_path)
                    .and_then(|metadata| metadata.modified())
                    .ok();
                self.settings_warning = join_warnings(warnings);
                // Settings close, on a board of either style.
                self.tools.panel = None;
                let editor = &mut self.board_editors.settings;
                if editor.busy == Some(SettingsBusy::Saving) {
                    editor.busy = None;
                    editor.status.clear();
                    editor.status_is_error = false;
                }
                self.apply_settings(ctx, settings);
            }
            Err(error) => {
                let status = format!(
                    "{}: {error:#}",
                    tr(
                        &draft.language,
                        "Không lưu được cài đặt",
                        "Could not save settings"
                    )
                );
                self.board_editors.settings.fail(status);
                ctx.request_repaint();
            }
        }
    }

    fn main_on_screen(&self) -> bool {
        self.visible && !self.minimized
    }

    /// Notice minimizing and restoring through the taskbar button.
    fn sync_minimized(&mut self, ctx: &egui::Context) {
        let minimized = self.visible && main_window_is_minimized();
        if minimized == self.minimized {
            return;
        }
        self.minimized = minimized;
        self.close_city_menu(ctx);
        if self.main_on_screen() {
            self.recenter_main_window(ctx);
        }
    }

    /// Bring the already-open weather window back in front of the app that
    /// covered it, without closing or moving it.
    fn raise_weather_window(&mut self, ctx: &egui::Context) {
        self.close_city_menu(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
            egui::viewport::WindowLevel::Normal,
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn set_window_visible(&mut self, ctx: &egui::Context, visible: bool) {
        self.close_city_menu(ctx);
        self.stop_main_window();
        if !visible && main_window_is_minimized() {
            park_minimized_main_window();
        }
        set_taskbar_button(visible);
        self.visible = visible;
        self.minimized = false;

        if visible {
            self.visible_since = Instant::now();
            append_log(&self.log_path, "widget show requested");
            // A normal window: another app clicked afterwards covers it
            // instead of the board staying in front. Sent explicitly so a
            // window created by an older topmost build cannot keep its level.
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::viewport::WindowLevel::Normal,
            ));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            install_main_drag_proc();
            if let Some(hwnd) = find_app_window() {
                set_window_icon(hwnd);
            }
            let home = self.main_home(ctx);
            let (size, (x, y)) = (home.size, home.position());
            self.main_position = (x, y);
            self.main_size = size;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                size.0 as f32,
                size.1 as f32,
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                x as f32, y as f32,
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        } else {
            append_log(&self.log_path, "widget hide requested");
            self.tools.panel = None;
            // Keep the root host technically visible but move it off-screen
            // at 1x1. Visible(false) can stop eframe's update loop, causing
            // the deferred menu/About windows to vanish and tray commands
            // to sit unprocessed.
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                HOST_HIDDEN_SIZE[0],
                HOST_HIDDEN_SIZE[1],
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                HOST_HIDDEN_POSITION[0],
                HOST_HIDDEN_POSITION[1],
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::viewport::WindowLevel::Normal,
            ));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        ctx.request_repaint();
    }

    /// Drop the blur of every closed surface (flyout toggle, click-outside,
    /// menu choice). Open surfaces request their own blur
    /// from their viewport with their real pixels-per-point; requesting it
    /// here too, with a different scale, is what made the glass flicker.
    fn sync_glass_backdrops(&self, ctx: &egui::Context) {
        HOST_BACKDROP_LOG_PATH.get_or_init(|| self.log_path.clone());
        HOST_BACKDROP_CONTEXT.get_or_init(|| ctx.clone());
        for (surface, open) in [
            (GlassSurface::Flyout, self.visible),
            (
                GlassSurface::ContextMenu,
                self.context_menu_open.load(Ordering::SeqCst),
            ),
            (GlassSurface::Hourly, self.hourly_popup_open()),
            (GlassSurface::Cities, self.city_menu.is_some()),
            (GlassSurface::About, self.about_open.load(Ordering::SeqCst)),
        ] {
            if !open {
                hide_glass_backdrop(surface);
            }
        }
    }

    /// Apply the saved theme, or the draft while Settings are open, plus the current
    /// Windows accent. Draft clicks apply on the next root frame; Windows theme/accent changes are picked up within
    /// a second without restarting. Closing Settings without saving
    /// returns every surface to the saved theme.
    fn sync_appearance(&mut self, ctx: &egui::Context) {
        let theme_choice = {
            let editor = &self.board_editors.settings;
            if editor.open {
                editor.draft.theme.clone()
            } else {
                self.settings.theme.clone()
            }
        };
        let due = self.last_appearance_check.elapsed() >= Duration::from_secs(1);
        if theme_choice == self.applied_theme_choice && !due {
            return;
        }
        if due {
            self.last_appearance_check = Instant::now();
        }
        let (accent, accent_inactive) = windows_accent_colors();
        let appearance = (theme_is_light(&theme_choice), accent, accent_inactive);
        self.applied_theme_choice = theme_choice;
        if appearance == self.applied_appearance {
            return;
        }
        self.applied_appearance = appearance;
        set_ui_appearance(appearance.0, appearance.1, appearance.2);
        ctx.request_repaint();
        for viewport in [
            context_menu_viewport_id(),
            hourly_popup_viewport_id(),
            city_menu_viewport_id(),
            about_viewport_id(),
        ] {
            ctx.request_repaint_of(viewport);
        }
    }

    /// The saved style, whatever Settings preview.
    fn saved_as_classic(&self) -> bool {
        BoardStyle::parse(&self.settings.board_style) == Some(BoardStyle::Classic)
    }

    /// The saved board style, or the draft while Settings of the classic board are
    /// open: choosing the circle there shows it, with the same draft in its own
    /// panel. The circle has no such preview.
    fn board_style(&self) -> BoardStyle {
        let editor = &self.board_editors.settings;
        let open = editor.open && self.tools.panel == Some(Tool::Settings);
        let style = if open && self.saved_as_classic() {
            &editor.draft.board_style
        } else {
            &self.settings.board_style
        };
        BoardStyle::parse(style).unwrap_or(BoardStyle::Circle)
    }

    fn circle_board(&self) -> bool {
        self.board_style() == BoardStyle::Circle
    }

    /// Esc closes the city dropdown or the side panel first, then leaves the
    /// maximized size. False when the board itself should close.
    fn escape_inside_board(&mut self, ctx: &egui::Context) -> bool {
        if self.city_menu.is_some() {
            self.close_city_menu(ctx);
            return true;
        }
        ctx.request_repaint();
        if self.tools.panel.take().is_some() {
            return true;
        }
        let maximized = self.maximized;
        self.set_maximized(ctx, false);
        maximized
    }

    /// What a click on a sector, or on the gear for Settings, does.
    fn toggle_board_panel(&mut self, ctx: &egui::Context, tool: board::Tool) {
        self.tools.toggle(tool);
        ctx.request_repaint();
    }

    fn sync_tray_icon(&mut self) {
        // Explorer can switch between light/dark taskbar while the app is
        // running; the registry read is cheap but not needed every frame.
        if self.last_taskbar_theme_check.elapsed() >= Duration::from_secs(5) {
            self.last_taskbar_theme_check = Instant::now();
            if let Some(light_theme) = taskbar_uses_light_theme() {
                self.taskbar_light_theme = light_theme;
            }
        }
        set_tray_look(tray_look(
            &self.settings,
            self.snapshot.as_ref(),
            self.last_error.is_some(),
            self.taskbar_light_theme,
        ));
    }

    fn hourly_popup_open(&self) -> bool {
        self.popup_with_menu
            .popup_open(TRAY.hovered.load(Ordering::SeqCst))
    }

    fn sync_popup_with_menu(&mut self) {
        self.popup_with_menu.sync(
            TRAY.hovered.load(Ordering::SeqCst),
            self.context_menu_open.load(Ordering::SeqCst),
        );
        POPUP_HELD.store(self.popup_with_menu.held, Ordering::SeqCst);
    }

    /// City name for the header of the main window.
    fn location_label(&self) -> String {
        let language = &self.settings.language;
        let name = self.settings.shown_name();
        if name.is_empty() {
            tr(language, "Vị trí hiện tại", "Current Location").into()
        } else {
            name
        }
    }

    /// One line: a problem or running refresh first, otherwise the age of
    /// the data.
    fn footer_text(&self) -> String {
        let language = &self.settings.language;
        if let Some(warning) = &self.settings_warning {
            return warning.clone();
        }
        let Some(weather) = &self.snapshot else {
            return self.status_message.clone();
        };
        if self.last_error.is_some() || self.refresh_in_flight {
            return self.status_message.clone();
        }
        let minutes = chrono::Utc::now()
            .signed_duration_since(weather.updated_at)
            .num_minutes()
            .max(0);
        format!(
            "{} {} ({minutes} {}) • {} • {}",
            tr(language, "Cập nhật", "Updated"),
            weather
                .updated_at
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M"),
            tr(language, "phút trước", "min ago"),
            weather.timezone,
            tr(language, "Nguồn: Open-Meteo", "Source: Open-Meteo"),
        )
    }

    /// Whether that line tells of a problem, not only the age of the data.
    fn footer_is_notice(&self) -> bool {
        self.settings_warning.is_some() || self.last_error.is_some()
    }

    fn hourly_popup_data(&self) -> HourlyPopupData {
        let language = &self.settings.language;
        let mut data = HourlyPopupData {
            title: self.settings.shown_name(),
            message: tray_status(&self.settings, self.last_error.is_some()).into(),
            fahrenheit: self.settings.unit_symbol() == "F",
            language: language.clone(),
            ..HourlyPopupData::default()
        };
        if data.title.is_empty() {
            data.title = tr(language, "Vị trí hiện tại", "Current Location").into();
        }
        if let Some(weather) = &self.snapshot {
            data.summary = format!(
                "{}°{} • {}",
                weather.current_temperature.round() as i64,
                self.settings.unit_symbol(),
                condition_label(weather.weather_code, &weather.condition, language)
            );
            data.hours = upcoming_hours(
                &weather.hourly,
                weather.updated_at,
                chrono::Utc::now(),
                HOURLY_POPUP_COLUMNS,
            );
            if data.hours.is_empty() {
                data.message = tr(
                    language,
                    "Dự báo đã cũ; đang chờ cập nhật.",
                    "The forecast is out of date; waiting for an update.",
                )
                .into();
            }
        }
        data
    }

    fn show_hourly_popup(&mut self, ctx: &egui::Context) {
        if !self.hourly_popup_open() {
            self.hourly_popup_rect = None;
            // Not showing the viewport closes its window.
            return;
        }
        // Created hidden like Settings: a new window is first shown empty and
        // in the default size of Windows.
        let created = find_window_by_title(HOURLY_POPUP_TITLE).is_some();
        if !created {
            ctx.request_repaint_after(Duration::from_millis(10));
        }
        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        let [x, y, width, height] = self
            .place_hourly_popup(pixels_per_point)
            .map(|value| (value / pixels_per_point) as f32);
        let viewport = egui::ViewportBuilder::default()
            .with_title(HOURLY_POPUP_TITLE)
            .with_position([x, y])
            .with_inner_size([width, height])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(egui::viewport::WindowLevel::AlwaysOnTop)
            .with_active(false)
            .with_taskbar(false)
            .with_visible(created);
        let data = self.hourly_popup_data();
        ctx.show_viewport_deferred(
            hourly_popup_viewport_id(),
            viewport,
            move |popup_ctx, _class| {
                if let Some(hwnd) = find_window_by_title(HOURLY_POPUP_TITLE) {
                    if HOURLY_POPUP_GLASS_NATIVE
                        .prepared_hwnd
                        .load(Ordering::SeqCst)
                        != hwnd as usize
                        // winit resets the style when it shows the window.
                        || !is_no_activate(hwnd)
                    {
                        ensure_no_activate(hwnd);
                    }
                }
                apply_liquid_glass_native(
                    HOURLY_POPUP_TITLE,
                    &HOURLY_POPUP_GLASS_NATIVE,
                    popup_ctx.pixels_per_point(),
                    [0.0, 0.0],
                    HOURLY_POPUP_RADIUS,
                );
                let glass = glass_level(popup_ctx, GlassSurface::Hourly);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(popup_ctx, |ui| {
                        paint_liquid_glass(
                            ui.painter(),
                            ui.max_rect(),
                            HOURLY_POPUP_RADIUS,
                            glass,
                            true,
                        );
                        paint_hourly_popup(ui, &data);
                    });
            },
        );
    }

    fn show_city_menu(&mut self, ctx: &egui::Context) {
        let Some(([x, y, width, height], opened)) = self.city_menu else {
            // Not showing the viewport closes its window.
            return;
        };
        let viewport = egui::ViewportBuilder::default()
            .with_title(CITY_MENU_TITLE)
            .with_position([x, y])
            .with_inner_size([width, height])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(egui::viewport::WindowLevel::AlwaysOnTop)
            // The main window keeps the focus and with it Esc.
            .with_active(false)
            .with_taskbar(false)
            .with_visible(true);
        let list = self.settings.city_list();
        let labels = city_labels(&list.cities, &self.settings.language);
        let command_tx = self.command_tx.clone();
        ctx.show_viewport_deferred(
            city_menu_viewport_id(),
            viewport,
            move |menu_ctx, _class| {
                if let Some(hwnd) = find_window_by_title(CITY_MENU_TITLE) {
                    if CITY_MENU_GLASS_NATIVE.prepared_hwnd.load(Ordering::SeqCst) != hwnd as usize
                    {
                        ensure_no_activate(hwnd);
                    }
                }
                apply_liquid_glass_native(
                    CITY_MENU_TITLE,
                    &CITY_MENU_GLASS_NATIVE,
                    menu_ctx.pixels_per_point(),
                    [0.0, 0.0],
                    CITY_MENU_RADIUS,
                );
                let glass = glass_level(menu_ctx, GlassSurface::Cities);
                let chosen = city_menu_panel(menu_ctx, &labels, list.active, opened, glass);
                let command = if let Some(index) = chosen {
                    Some(AppCommand::SelectCity(list.cities[index].clone()))
                } else {
                    menu_ctx
                        .input(|input| {
                            input.key_pressed(egui::Key::Escape)
                                || input.viewport().close_requested()
                        })
                        .then_some(AppCommand::CloseCityMenu)
                };
                if let Some(command) = command {
                    let _ = command_tx.send(command);
                    menu_ctx.request_repaint_of(egui::ViewportId::ROOT);
                    wake_app_window();
                }
            },
        );
    }

    fn updater(&self) -> std::sync::MutexGuard<'_, Updater> {
        self.updater
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run `work` on its own thread and hand its result to
    /// `process_update_events`.
    fn update_worker(&self, work: impl FnOnce() -> UpdateEvent + Send + 'static) {
        let tx = self.update_tx.clone();
        let ctx = HOST_BACKDROP_CONTEXT.get().cloned();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            // Only the root may be named from another thread, see
            // `note_glass_change`.
            if let Some(ctx) = ctx {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            wake_app_window();
        });
    }

    fn check_for_updates(&mut self, manual: bool) {
        let request = self.updater().begin_check(manual);
        if let Some(generation) = request {
            append_log(
                &self.log_path,
                if manual {
                    "update: checking, asked by the user"
                } else {
                    "update: automatic check"
                },
            );
            self.update_worker(move || UpdateEvent::Checked(generation, update::check()));
        }
    }

    /// A click on an update button, in About or in the weather window.
    fn update_action(&mut self, ctx: &egui::Context, action: UpdateAction) {
        // Also drops clicks on buttons that are no longer there.
        let accepted = {
            let updater = self.updater();
            !updater.settling() && updater.actions().contains(&action)
        };
        if !accepted {
            return;
        }
        match action {
            UpdateAction::Check => self.check_for_updates(true),
            UpdateAction::Install => {
                let request = self.updater().begin_download();
                let exe = env::current_exe();
                if let Some((generation, offer, progress)) = request {
                    append_log(
                        &self.log_path,
                        &format!("update: downloading {}", offer.version),
                    );
                    let updates = self.updates_folder.clone();
                    self.update_worker(move || {
                        let result = exe
                            .map_err(|error| UpdateError::Install(error.to_string()))
                            .and_then(|exe| update::download(&offer, &updates, &exe, &progress));
                        UpdateEvent::Downloaded(generation, result)
                    });
                    // Progress, and the way to cancel, are shown there.
                    if !self.about_open.load(Ordering::SeqCst) {
                        self.open_about(ctx);
                    }
                }
            }
            UpdateAction::Cancel => {
                append_log(&self.log_path, "update: cancelled");
                self.updater().cancel();
            }
            UpdateAction::Restart => {
                let staged = self.updater().begin_restart();
                let exe = env::current_exe();
                if let Some(staged) = staged {
                    append_log(
                        &self.log_path,
                        &format!("update: installing {}", staged.version),
                    );
                    let updates = self.updates_folder.clone();
                    self.update_worker(move || {
                        UpdateEvent::Replaced(
                            exe.map_err(|error| UpdateError::Install(error.to_string()))
                                .and_then(|exe| update::install_and_start(&staged, &exe, &updates)),
                        )
                    });
                }
            }
            UpdateAction::Later => {
                self.updater().remind_later();
                self.about_open.store(false, Ordering::SeqCst);
            }
            UpdateAction::ViewRelease => update::open_page(self.updater().release_page()),
        }
        ctx.request_repaint();
        ctx.request_repaint_of(about_viewport_id());
    }

    fn process_update_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.update_rx.try_recv() {
            match event {
                UpdateEvent::Checked(generation, result) => {
                    append_log(
                        &self.log_path,
                        &match &result {
                            Ok(Some(offer)) => format!("update: {} is available", offer.version),
                            Ok(None) => format!("update: {} is current", update::CURRENT_VERSION),
                            Err(error) => format!("update: check failed: {error}"),
                        },
                    );
                    self.updater().checked(generation, result);
                }
                UpdateEvent::Downloaded(generation, result) => {
                    append_log(
                        &self.log_path,
                        &match &result {
                            Ok(staged) => format!("update: {} verified and ready", staged.version),
                            Err(error) => format!("update: not downloaded: {error}"),
                        },
                    );
                    self.updater().downloaded(generation, result);
                }
                UpdateEvent::Replaced(Ok(())) => {
                    append_log(&self.log_path, "update: new version started; exiting");
                    remove_tray_icon();
                    std::process::exit(0);
                }
                UpdateEvent::Replaced(Err(error)) => {
                    append_log(&self.log_path, &format!("update: not installed: {error}"));
                    self.updater().restart_failed(error);
                }
            }
            ctx.request_repaint_of(about_viewport_id());
        }

        let uptime = self.started.elapsed();
        let due = self
            .updater()
            .auto_check_due(Instant::now(), uptime, self.online);
        if due {
            self.check_for_updates(false);
        }
        // This version draws its windows and has survived a few seconds, so
        // the one it replaced is no longer needed.
        if !self.update_cleanup_started && uptime >= Duration::from_secs(5) {
            self.update_cleanup_started = true;
            let updates = self.updates_folder.clone();
            let log_path = self.log_path.clone();
            std::thread::spawn(move || {
                let result = env::current_exe().ok().and_then(|exe| {
                    update::finish_update(&updates, &exe, update::Version::current())
                });
                if let Some(message) = result {
                    append_log(&log_path, &message);
                }
            });
        }
    }

    fn open_about(&mut self, ctx: &egui::Context) {
        self.close_city_menu(ctx);
        if self.about_position.is_none() {
            let card = (
                ABOUT_WIDTH as f64 - ABOUT_INSET as f64 * 2.0,
                ABOUT_HEIGHT as f64 - ABOUT_INSET as f64 * 2.0,
            );
            let (x, y) = centered_position(self.work_area_points(ctx), card);
            self.about_position = Some(egui::pos2(
                (x - ABOUT_INSET as f64) as f32,
                (y - ABOUT_INSET as f64) as f32,
            ));
        }
        self.about_open.store(true, Ordering::SeqCst);
        self.about_focus_pending = true;
        ctx.send_viewport_cmd_to(
            about_viewport_id(),
            egui::ViewportCommand::WindowLevel(egui::viewport::WindowLevel::Normal),
        );
        ctx.send_viewport_cmd_to(about_viewport_id(), egui::ViewportCommand::Visible(true));
        ctx.request_repaint_of(about_viewport_id());
        ctx.request_repaint();
    }

    fn close_about(&mut self, ctx: &egui::Context) {
        if self.about_open.swap(false, Ordering::SeqCst) {
            self.about_focus_pending = false;
            ctx.send_viewport_cmd_to(about_viewport_id(), egui::ViewportCommand::Visible(false));
        }
    }

    fn show_about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd_to(about_viewport_id(), egui::ViewportCommand::Visible(false));
            return;
        }
        let mut viewport = egui::ViewportBuilder::default()
            .with_title(ABOUT_TITLE)
            .with_inner_size([ABOUT_WIDTH, ABOUT_HEIGHT])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(true)
            // A normal window like the weather window and Settings: another
            // app clicked afterwards covers About instead of it staying in
            // front, and the taskbar button brings it back.
            .with_window_level(egui::viewport::WindowLevel::Normal)
            .with_visible(true);
        if let Some(position) = self.about_position {
            viewport = viewport.with_position(position);
        }
        if self.about_focus_pending {
            if find_window_by_title(ABOUT_TITLE).is_some() {
                ctx.send_viewport_cmd_to(about_viewport_id(), egui::ViewportCommand::Focus);
                self.about_focus_pending = false;
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
        let about_open = Arc::clone(&self.about_open);
        let parent_ctx = ctx.clone();
        let language = self.settings.language.clone();
        let updater = Arc::clone(&self.updater);
        let command_tx = self.command_tx.clone();
        ctx.show_viewport_deferred(about_viewport_id(), viewport, move |about_ctx, _| {
            let close = about_ctx.input(|input| {
                input.viewport().close_requested() || input.key_pressed(egui::Key::Escape)
            });
            if close {
                about_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                about_open.store(false, Ordering::SeqCst);
                about_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                parent_ctx.request_repaint();
                wake_app_window();
                return;
            }
            apply_liquid_glass_native(
                ABOUT_TITLE,
                &ABOUT_GLASS_NATIVE,
                about_ctx.pixels_per_point(),
                [ABOUT_INSET, ABOUT_INSET],
                22.0,
            );
            let glass = glass_level(about_ctx, GlassSurface::About);
            let (close, action) = {
                let updater = updater
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if updater.download_share().is_some() {
                    about_ctx.request_repaint_after(Duration::from_millis(100));
                }
                about_panel(about_ctx, &language, &updater, glass)
            };
            if let Some(action) = action {
                let _ = command_tx.send(AppCommand::Update(action));
                about_ctx.request_repaint_of(egui::ViewportId::ROOT);
                wake_app_window();
            }
            if close {
                about_open.store(false, Ordering::SeqCst);
                about_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                parent_ctx.request_repaint();
                wake_app_window();
            }
        });
    }

    fn show_context_menu(&mut self, ctx: &egui::Context) {
        if !self.context_menu_open.load(Ordering::SeqCst) {
            self.context_menu_was_open = false;
            self.context_menu_rect = None;
            ctx.send_viewport_cmd_to(
                context_menu_viewport_id(),
                egui::ViewportCommand::Visible(false),
            );
            return;
        }

        let pixels_per_point = ctx.pixels_per_point().max(0.5) as f64;
        let rect = match self.context_menu_rect {
            Some(rect) => rect,
            None => self.place_context_menu(ctx, pixels_per_point),
        };
        self.context_menu_rect = Some(rect);
        let [x, y, ..] = rect.map(|value| (value / pixels_per_point) as f32);
        let viewport = egui::ViewportBuilder::default()
            .with_title(CONTEXT_MENU_TITLE)
            .with_position([x, y])
            .with_inner_size([CONTEXT_MENU_WIDTH, CONTEXT_MENU_HEIGHT])
            .with_min_inner_size([CONTEXT_MENU_WIDTH, CONTEXT_MENU_HEIGHT])
            .with_max_inner_size([CONTEXT_MENU_WIDTH, CONTEXT_MENU_HEIGHT])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(egui::viewport::WindowLevel::AlwaysOnTop)
            .with_active(true)
            .with_taskbar(false)
            .with_visible(true);

        ctx.send_viewport_cmd_to(
            context_menu_viewport_id(),
            egui::ViewportCommand::Visible(true),
        );
        ctx.send_viewport_cmd_to(
            context_menu_viewport_id(),
            egui::ViewportCommand::WindowLevel(egui::viewport::WindowLevel::AlwaysOnTop),
        );
        ctx.send_viewport_cmd_to(
            context_menu_viewport_id(),
            egui::ViewportCommand::OuterPosition(egui::pos2(x, y)),
        );
        ctx.send_viewport_cmd_to(
            context_menu_viewport_id(),
            egui::ViewportCommand::InnerSize(egui::vec2(CONTEXT_MENU_WIDTH, CONTEXT_MENU_HEIGHT)),
        );
        if !self.context_menu_was_open {
            // Focus it once so Esc and click-outside dismissal work without
            // repeatedly stealing focus. The window is created after the
            // first pass; a focus request sent before that would be lost.
            if find_window_by_title(CONTEXT_MENU_TITLE).is_some() {
                ctx.send_viewport_cmd_to(context_menu_viewport_id(), egui::ViewportCommand::Focus);
                self.context_menu_was_open = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
        reassert_context_menu_native(rect);

        let context_menu_open = Arc::clone(&self.context_menu_open);
        let context_menu_has_focus = Arc::clone(&self.context_menu_has_focus);
        let context_menu_open_tick_ms = Arc::clone(&self.context_menu_open_tick_ms);
        let command_tx = self.command_tx.clone();
        let parent_ctx = ctx.clone();
        let menu_log_path = self.log_path.clone();
        let menu_language = self.settings.language.clone();
        let update_label = update_menu_label(&self.updater(), &menu_language);

        ctx.show_viewport_deferred(
            context_menu_viewport_id(),
            viewport,
            move |menu_ctx, _class| {
                let close_menu = |reason: &str| {
                    if context_menu_open.swap(false, Ordering::SeqCst) {
                        append_log(
                            &menu_log_path,
                            &format!("widget context menu closed: {reason}"),
                        );
                    }
                    context_menu_has_focus.store(false, Ordering::SeqCst);
                    context_menu_open_tick_ms.store(0, Ordering::SeqCst);
                    menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    parent_ctx.request_repaint();
                    wake_app_window();
                };

                if menu_ctx.input(|input| input.viewport().close_requested()) {
                    menu_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    close_menu("close requested");
                    return;
                }
                if menu_ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                    close_menu("Escape");
                    return;
                }

                match menu_ctx.input(|input| input.viewport().focused) {
                    Some(true) => context_menu_has_focus.store(true, Ordering::SeqCst),
                    Some(false) if context_menu_has_focus.load(Ordering::SeqCst) => {
                        if cursor_position()
                            .is_some_and(|point| point_in_rect(point, tray_anchor()))
                        {
                            // A press on our icon: its own click event closes
                            // the menu. Closing here would make a right click
                            // open it again.
                            context_menu_has_focus.store(false, Ordering::SeqCst);
                        } else {
                            // Clicking the desktop, taskbar or another app takes
                            // focus away from the menu, matching a native
                            // context menu's click-outside dismissal.
                            close_menu("focus lost");
                            return;
                        }
                    }
                    _ => {}
                }

                let mut selected = None;
                apply_liquid_glass_native(
                    CONTEXT_MENU_TITLE,
                    &CONTEXT_MENU_GLASS_NATIVE,
                    menu_ctx.pixels_per_point(),
                    [CONTEXT_MENU_INSET, CONTEXT_MENU_INSET],
                    16.0,
                );
                let glass = glass_level(menu_ctx, GlassSurface::ContextMenu);
                egui::CentralPanel::default()
                    .frame(context_menu_frame())
                    .show(menu_ctx, |ui| {
                        apply_liquid_glass_visuals(ui);
                        paint_liquid_glass(
                            ui.painter(),
                            ui.max_rect().expand(CONTEXT_MENU_INSET),
                            16.0,
                            glass,
                            menu_ctx
                                .input(|input| input.viewport().focused)
                                .unwrap_or(true),
                        );
                        context_menu_style(ui);
                        selected = context_menu_items(ui, &menu_language, &update_label);
                    });

                let command = match selected {
                    None => return,
                    Some(MenuItem::Refresh) => AppCommand::Refresh,
                    Some(MenuItem::Settings) => AppCommand::OpenSettings,
                    Some(MenuItem::CheckUpdates) => AppCommand::CheckUpdates,
                    Some(MenuItem::About) => AppCommand::OpenAbout,
                    Some(MenuItem::Exit) => {
                        append_log(
                            &menu_log_path,
                            "app shutdown requested from widget context menu",
                        );
                        remove_tray_icon();
                        std::process::exit(0);
                    }
                };
                if !matches!(command, AppCommand::Refresh) {
                    park_foreground();
                }
                let _ = command_tx.send(command);
                close_menu("item selected");
            },
        );
    }

    fn process_refresh(&mut self, ctx: &egui::Context) {
        let mut start_pending = false;
        while let Ok((path, weather)) = self.caches_rx.try_recv() {
            // What came from the network since then is newer.
            self.known_weather.entry(path).or_insert(weather);
        }

        loop {
            match self.refresh_rx.try_recv() {
                Ok((generation, result, cache_error)) => {
                    let asked = |running: &RunningRefresh| running.generation == generation;
                    let index = self.refreshes.iter().position(asked);
                    let running = index.map(|index| self.refreshes.remove(index));
                    if generation != self.refresh_generation {
                        // For a city that was shown before.
                        if let (Some(running), Ok(weather)) = (running, result) {
                            let city = running.settings.shown_city();
                            let path = city_cache_path(&self.cache_path, &city);
                            self.known_weather.insert(path, weather);
                        }
                        continue;
                    }
                    self.refresh_in_flight = false;

                    match result {
                        Ok(snapshot) => {
                            self.online = true;
                            self.snapshot = Some(snapshot);
                            self.last_error = None;
                            self.status_message = match cache_error {
                                None => tr(
                                    &self.settings.language,
                                    "Đã cập nhật thời tiết.",
                                    "Weather updated.",
                                )
                                .into(),
                                Some(error) => {
                                    format!(
                                        "{}: {error}",
                                        tr(
                                            &self.settings.language,
                                            "Đã cập nhật thời tiết nhưng không lưu được bộ nhớ đệm",
                                            "Weather updated, but cache could not be saved",
                                        )
                                    )
                                }
                            };
                        }
                        Err(error) => {
                            // The tooltip must not keep saying "loading"
                            // forever when the fetch has already failed.
                            self.last_error = Some(format!("{error:#}"));
                            self.status_message = if let Some(cached) = &self.snapshot {
                                format!(
                                    "{} {}. {error:#}",
                                    tr(
                                        &self.settings.language,
                                        "Mất mạng hoặc cập nhật lỗi; đang hiện dữ liệu lưu lúc",
                                        "Offline or update failed; showing weather saved at",
                                    ),
                                    cached
                                        .updated_at
                                        .with_timezone(&chrono::Local)
                                        .format("%Y-%m-%d %H:%M"),
                                )
                            } else {
                                format!(
                                    "{}: {error:#}",
                                    tr(
                                        &self.settings.language,
                                        "Không tải được thời tiết",
                                        "Unable to load weather"
                                    )
                                )
                            };
                        }
                    }

                    if self.refresh_pending {
                        self.refresh_pending = false;
                        start_pending = true;
                    }
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }

        if start_pending {
            self.start_refresh(ctx);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        remove_tray_icon();
        append_log(
            &self.log_path,
            "app shutdown: native application loop ended",
        );
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // eframe applies this clear colour to every viewport, including the
        // deferred popups. It must therefore stay fully transparent: an
        // opaque clear colour would paint dark corners around the rounded
        // cards. The flyout, context menu and
        // About windows paint translucent liquid-glass cards over this
        // transparent clear colour, with a HostBackdropBrush backdrop
        // window behind each card supplying the real background blur.
        // The 1x1
        // off-screen host likewise stays invisible.
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keep polling while this frame loop is alive; the background pump
        // wakes it when the window is hidden.
        ctx.request_repaint_after(Duration::from_millis(
            if SURFACE_OPEN.load(Ordering::SeqCst) {
                250
            } else {
                1_000
            },
        ));

        repaint_changed_glass(ctx);
        self.process_main_drag(ctx);
        self.sync_minimized(ctx);
        self.step_main_window(ctx);
        self.process_commands(ctx);
        self.process_outside_left_click(ctx);
        self.close_city_menu_behind_other_app(ctx);
        self.sync_popup_with_menu();
        self.process_settings_actions(ctx);
        self.process_settings_events(ctx);
        self.sync_board_editors();
        self.sync_appearance(ctx);
        self.process_place_names(ctx);
        self.process_refresh(ctx);
        self.process_update_events(ctx);

        if ctx.input(|input| input.viewport().close_requested()) {
            // Alt+F4 / a close request hides the flyout instead of quitting
            // the app. Exit remains available from the widget context menu.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.visible {
                append_log(&self.log_path, "widget close request; hiding flyout");
                self.close_about(ctx);
                self.set_window_visible(ctx, false);
            } else {
                append_log(&self.log_path, "host close request ignored");
            }
        }

        if self.last_settings_check.elapsed() >= Duration::from_secs(1) {
            self.last_settings_check = Instant::now();
            self.reload_settings_if_changed(ctx);
            let home = self.main_home(ctx);
            if self.maximized
                && self.main_on_screen()
                && (self.main_position, self.main_size) != (home.position(), home.size)
            {
                // The taskbar or the resolution changed.
                self.recenter_main_window(ctx);
            }
        }

        let refresh_interval = Duration::from_secs(self.settings.refresh_minutes * 60);
        let refresh_due = self
            .last_refresh_attempt
            .is_none_or(|attempt| attempt.elapsed() >= refresh_interval);
        if refresh_due && !self.refresh_in_flight {
            self.start_refresh(ctx);
        }

        self.sync_tray_icon();
        self.show_context_menu(ctx);
        self.show_city_menu(ctx);
        self.show_hourly_popup(ctx);
        self.show_about_window(ctx);
        SURFACE_OPEN.store(
            self.visible
                || self.context_menu_open.load(Ordering::SeqCst)
                || self.about_open.load(Ordering::SeqCst)
                || self.hourly_popup_open(),
            Ordering::SeqCst,
        );
        self.sync_glass_backdrops(ctx);

        let mut escape = self.visible && ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if escape {
            // One key press closes one thing, the popup first.
            self.escape_popup();
            ctx.request_repaint();
            escape = self
                .popup_escaped
                .take()
                .is_none_or(|at| at.elapsed() > Duration::from_millis(300));
        }
        let circle = self.circle_board();
        if escape && !self.escape_inside_board(ctx) {
            self.set_window_visible(ctx, false);
            self.sync_glass_backdrops(ctx);
        }
        let standing = !self.maximized && self.main_glide.is_none();
        MAIN_SIZABLE.store(self.visible && standing, Ordering::SeqCst);

        if !self.visible {
            return;
        }

        let (area, radius) = self.main_card(ctx);
        apply_liquid_glass_native(
            WINDOW_TITLE,
            &FLYOUT_GLASS_NATIVE,
            ctx.pixels_per_point(),
            [0.0, 0.0],
            radius,
        );
        let glass = glass_level(ctx, GlassSurface::Flyout);
        let motion = self.main_on_screen() && windows_animations_enabled();
        let view = board::BoardView {
            state: self.tools,
            animate: motion,
            notice: self.footer_is_notice(),
        };
        let panel = WeatherPanel {
            settings: &self.settings,
            snapshot: self.snapshot.as_ref(),
            location: self.location_label(),
            footer: self.footer_text(),
            failed: self.last_error.is_some(),
            cities_open: self.city_menu.is_some(),
            maximized: self.maximized,
            radius,
            motion,
            update: self.updater().reminder(),
            now: chrono::Utc::now(),
        };
        let editors = &mut self.board_editors;
        let (actions, board_actions) = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                apply_liquid_glass_visuals(ui);
                let focused = ctx.input(|input| input.viewport().focused).unwrap_or(true);
                let builder = egui::UiBuilder::new().max_rect(area);
                ui.scope_builder(builder, |ui| {
                    ui.set_clip_rect(area);
                    styled_board(ui, &panel, &view, circle, editors, glass, focused)
                })
                .inner
            })
            .inner;

        if let Some(tool) = board_actions.tool {
            self.toggle_board_panel(ctx, tool);
        }
        if board_actions.close_panel {
            self.tools.panel = None;
            ctx.request_repaint();
        }
        if let Some(city) = board_actions
            .city
            .and_then(|index| self.settings.cities.get(index).cloned())
        {
            self.select_city(ctx, &city);
        }

        if actions.refresh {
            self.reload_settings_if_changed(ctx);
            self.start_refresh(ctx);
        }
        if actions.open_settings {
            self.toggle_board_panel(ctx, Tool::Settings);
        }
        if actions.pressed_beside_city {
            self.close_city_menu(ctx);
        }
        if actions.toggle_cities {
            self.toggle_city_menu(ctx);
        }
        if let Some(action) = actions.update {
            self.update_action(ctx, action);
        }
        if actions.maximize {
            self.set_maximized(ctx, !self.maximized);
        }
        if actions.drag && standing {
            begin_main_drag();
        }
        if actions.minimize || actions.close {
            // Both buttons hide the window to the tray, together with its
            // taskbar button. Closing also takes About along;
            // minimizing leaves it open.
            append_log(
                &self.log_path,
                if actions.close {
                    "weather window close button; hiding"
                } else {
                    "weather window minimize button; hiding to tray"
                },
            );
            if actions.close {
                self.close_about(ctx);
            }
            self.set_window_visible(ctx, false);
            self.sync_glass_backdrops(ctx);
        }
    }
}

// ---------------------------------------------------------------------------
// Main weather window: a landscape panel with the current weather on the left
// and two strips of columns, hours and days, on the right
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct PanelActions {
    refresh: bool,
    open_settings: bool,
    minimize: bool,
    /// Fill the work area, or go back to the former size.
    maximize: bool,
    close: bool,
    /// The left button went down on an empty area.
    drag: bool,
    /// The city name or its chevron was clicked.
    toggle_cities: bool,
    /// The left button went down anywhere else.
    pressed_beside_city: bool,
    update: Option<UpdateAction>,
}

struct WeatherPanel<'a> {
    settings: &'a Settings,
    snapshot: Option<&'a WeatherSnapshot>,
    location: String,
    footer: String,
    /// The last update did not work.
    failed: bool,
    cities_open: bool,
    maximized: bool,
    /// Rounding of the window, also on the way to its maximized size.
    radius: f32,
    /// Changes of the layout may glide.
    motion: bool,
    /// A new version to offer, and whether it is already downloaded.
    update: Option<(update::Version, bool)>,
    now: chrono::DateTime<chrono::Utc>,
}

/// Below this size the panel is not drawn at all.
const PANEL_MIN_SIZE: [f32; 2] = [340.0, 260.0];
const PANEL_MARGIN: f32 = 16.0;
const PANEL_HEADER_HEIGHT: f32 = 52.0;
const PANEL_FOOTER_HEIGHT: f32 = 32.0;
const PANEL_GAP: f32 = 10.0;
const PANEL_LEFT_WIDTH: f32 = 212.0;
const HOUR_COLUMN_WIDTH: f32 = 52.0;
/// Seven of the ten days show at full width; the rest scroll into view.
const DAY_COLUMN_WIDTH: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct PanelLayout {
    header: egui::Rect,
    current: egui::Rect,
    hourly: egui::Rect,
    daily: egui::Rect,
    footer: egui::Rect,
}

fn panel_layout(card: egui::Rect) -> PanelLayout {
    let inner = card.shrink2(egui::vec2(PANEL_MARGIN, 0.0));
    let top = card.top() + PANEL_HEADER_HEIGHT;
    let bottom = card.bottom() - PANEL_FOOTER_HEIGHT;
    let strips_left = inner.left() + PANEL_LEFT_WIDTH + PANEL_GAP;
    // The day columns carry one more label, so they get the larger half.
    let hourly_bottom = top + (bottom - top - PANEL_GAP) * 0.44;
    let rect = |left, top, right, bottom| {
        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom))
    };
    PanelLayout {
        header: rect(inner.left(), card.top() + 10.0, inner.right(), top - 8.0),
        current: rect(inner.left(), top, inner.left() + PANEL_LEFT_WIDTH, bottom),
        hourly: rect(strips_left, top, inner.right(), hourly_bottom),
        daily: rect(
            strips_left,
            hourly_bottom + PANEL_GAP,
            inner.right(),
            bottom,
        ),
        footer: rect(inner.left(), bottom, inner.right(), card.bottom()),
    }
}

/// Where a day's heat bar starts and ends between the warmest (0.0, top) and
/// the coldest (1.0, bottom) temperature of all days, so days compare.
fn day_bar_span(low: f64, high: f64, coldest: f64, warmest: f64) -> (f32, f32) {
    let span = (warmest - coldest).max(1.0);
    let share = |value: f64| ((warmest - value) / span).clamp(0.0, 1.0) as f32;
    (share(low.max(high)), share(low.min(high)))
}

/// Vertical bar with round ends, coloured by the temperature at each height.
fn paint_heat_bar(
    painter: &egui::Painter,
    x: f32,
    (top, bottom): (f32, f32),
    width: f32,
    (high, low): (f64, f64),
    fahrenheit: bool,
) {
    // One mesh for body and round ends, with a one-pixel soft edge, so the
    // ends are exactly as wide as the body.
    let radius = width / 2.0;
    let scale = painter.pixels_per_point();
    let feather = 1.0 / scale;
    let center = (x * scale).round() / scale;
    const CAP_STEPS: u32 = 8;
    const BODY_STEPS: u32 = 24;
    let (start, end) = (top + radius, (bottom - radius).max(top + radius));
    let cap = |step: u32| {
        let angle = step as f32 / CAP_STEPS as f32 * std::f32::consts::FRAC_PI_2;
        (radius * angle.cos(), radius * angle.sin())
    };
    let mut rows = Vec::new();
    for step in 0..CAP_STEPS {
        let (rise, half) = cap(step);
        rows.push((start - rise, half));
    }
    for step in 0..=BODY_STEPS {
        let share = step as f32 / BODY_STEPS as f32;
        rows.push((egui::lerp(start..=end, share), radius));
    }
    for step in (0..CAP_STEPS).rev() {
        let (drop, half) = cap(step);
        rows.push((end + drop, half));
    }
    let length = (end - start + width).max(1.0);
    let mut mesh = egui::Mesh::default();
    for (row, (y, half)) in rows.into_iter().enumerate() {
        let share = ((y - (start - radius)) / length).clamp(0.0, 1.0) as f64;
        let color = temperature_color(high + (low - high) * share, fahrenheit);
        let (solid, soft) = ((half - feather / 2.0).max(0.0), half + feather / 2.0);
        for (offset, color) in [
            (-soft, egui::Color32::TRANSPARENT),
            (-solid, color),
            (solid, color),
            (soft, egui::Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(egui::pos2(center + offset, y), color);
        }
        if row > 0 {
            let below = row as u32 * 4;
            for column in 0..3 {
                let (left, up) = (below + column, below - 4 + column);
                mesh.add_triangle(up, up + 1, left);
                mesh.add_triangle(up + 1, left + 1, left);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn draw_metric_icon(painter: &egui::Painter, c: egui::Pos2, index: usize) {
    let stroke = egui::Stroke::new(1.8_f32, flyout_palette::SECONDARY());
    match index {
        0 => {
            painter.line_segment(
                [c + egui::vec2(0.0, -9.0), c + egui::vec2(0.0, 4.0)],
                stroke,
            );
            painter.circle_stroke(c + egui::vec2(0.0, 6.0), 4.5, stroke);
        }
        1 => {
            for dy in [-6.0, 0.0, 6.0] {
                painter.line_segment([c + egui::vec2(-9.0, dy), c + egui::vec2(6.0, dy)], stroke);
            }
            painter.circle_stroke(c + egui::vec2(7.0, -6.0), 3.0, stroke);
        }
        2 => {
            painter.circle_stroke(c, 5.0, stroke);
            for step in 0..8 {
                let angle = step as f32 * std::f32::consts::PI / 4.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment([c + dir * 7.5, c + dir * 10.5], stroke);
            }
        }
        _ => {
            painter.add(egui::Shape::closed_line(
                vec![
                    c + egui::vec2(0.0, -10.0),
                    c + egui::vec2(6.0, 2.0),
                    c + egui::vec2(4.0, 8.0),
                    c + egui::vec2(-4.0, 8.0),
                    c + egui::vec2(-6.0, 2.0),
                ],
                stroke,
            ));
        }
    }
}

/// One line of text, shortened with "…" when it is wider than `max_width`.
fn single_line(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    color: egui::Color32,
    max_width: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        egui::FontId::proportional(size),
        color,
    );
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

fn paint_centered(painter: &egui::Painter, center: egui::Pos2, galley: Arc<egui::Galley>) {
    let min = center - galley.size() / 2.0;
    painter.galley(min, galley, flyout_palette::PRIMARY());
}

/// Card with equal columns that scroll sideways by wheel or drag. `paint`
/// draws one column; the first one gets a light highlight.
fn column_strip(
    ui: &mut egui::Ui,
    card: egui::Rect,
    id: &str,
    title: &str,
    glass: f32,
    (count, column_width): (usize, f32),
    mut paint: impl FnMut(&egui::Painter, egui::Rect, usize),
) {
    // Without a title the columns take its place, and a line below them shows
    // where in the strip they are.
    let framed = title.is_empty();
    if !framed {
        ui.painter()
            .rect_filled(card, egui::CornerRadius::same(16), glass_card_fill(glass));
    }
    let title = single_line(
        ui.painter(),
        title,
        12.5,
        flyout_palette::MUTED(),
        card.width() - 28.0,
    );
    ui.painter().galley(
        card.min + egui::vec2(14.0, 8.0),
        title,
        flyout_palette::MUTED(),
    );
    // Clips exactly at its own edges, inside the rounded card.
    let viewport = if framed {
        card.shrink2(egui::vec2(10.0, 0.0))
            .with_min_y(card.top() + 8.0)
            .with_max_y(card.bottom() - 16.0)
    } else {
        strip_viewport(card)
    };
    let scrolled = ui.scope_builder(egui::UiBuilder::new().max_rect(viewport), |ui| {
        ui.visuals_mut().clip_rect_margin = 0.0;
        // A plain mouse wheel scrolls sideways.
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal()
            .id_salt(id)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let (content, _) = ui.allocate_exact_size(
                    egui::vec2(column_width * count as f32, viewport.height()),
                    egui::Sense::hover(),
                );
                for index in 0..count {
                    let column = egui::Rect::from_min_size(
                        content.min + egui::vec2(column_width * index as f32, 0.0),
                        egui::vec2(column_width, content.height()),
                    );
                    if index == 0 {
                        ui.painter().rect_filled(
                            column.shrink2(egui::vec2(2.0, 0.0)),
                            egui::CornerRadius::same(10),
                            flyout_palette::HIGHLIGHT(),
                        );
                    }
                    paint(ui.painter(), column, index);
                }
            })
    });
    let (whole, seen) = (
        scrolled.inner.content_size.x,
        scrolled.inner.inner_rect.width(),
    );
    if framed && whole > seen + 1.0 {
        let track = viewport
            .with_min_y(card.bottom() - 9.0)
            .with_max_y(card.bottom() - 6.0);
        let from = scrolled.inner.state.offset.x / whole * track.width();
        let part = egui::Rect::from_min_size(
            track.min + egui::vec2(from, 0.0),
            egui::vec2(seen / whole * track.width(), track.height()),
        );
        let gold = egui::Color32::from_rgb(0xc8, 0x92, 0x3f);
        let radius = egui::CornerRadius::same(2);
        ui.painter()
            .rect_filled(track, radius, gold.gamma_multiply(0.28));
        ui.painter()
            .rect_filled(part.intersect(track), radius, gold);
    }
}

fn strip_viewport(card: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        card.min + egui::vec2(10.0, 27.0),
        card.max - egui::vec2(10.0, 7.0),
    )
}

/// Whole columns only, at least `minimum` wide, so none is cut in half
/// before scrolling.
fn fitted_columns(available: f32, minimum: f32, count: usize) -> f32 {
    (available / minimum)
        .floor()
        .max(1.0)
        .min(count.max(1) as f32)
}

/// Width of the columns of a strip. While the board changes its size, one more
/// or one less does not pop up: the others make room.
fn strip_column_width(
    ui: &egui::Ui,
    card: egui::Rect,
    id: &str,
    (minimum, count): (f32, usize),
    motion: bool,
) -> f32 {
    let available = strip_viewport(card).width();
    let columns = fitted_columns(available, minimum, count);
    let seconds = if motion { motion::PANEL_SECONDS } else { 0.0 };
    let id = ui.id().with((id, "columns"));
    available / motion::glide(ui.ctx(), id, columns, seconds)
}

/// The circle or the classic board. A change fades from one to the other: the
/// picture stays below while the classic board comes or goes above it.
fn styled_board(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    view: &board::BoardView,
    circle: bool,
    editors: &mut board::BoardEditors,
    glass: f32,
    focused: bool,
) -> (PanelActions, board::BoardActions) {
    /// Share of the way after which the picture is covered. The blur behind the
    /// glass comes last, and goes first.
    const COVERED: f32 = 0.8;
    let seconds = if panel.motion {
        motion::STYLE_SECONDS
    } else {
        0.0
    };
    let goal = if circle { 0.0 } else { 1.0 };
    let way = motion::glide(ui.ctx(), egui::Id::new("board-style"), goal, seconds);
    let area = ui.max_rect();
    let place = |id| egui::UiBuilder::new().id_salt(id).max_rect(area);
    let mut seen = (PanelActions::default(), board::BoardActions::default());
    if way < COVERED {
        ui.scope_builder(place("circle-board"), |ui| {
            if circle {
                seen = board::circle::board(ui, panel, view, editors, glass, focused);
            } else {
                freeze_ui(ui);
                board::circle::board(ui, panel, view, editors, glass, focused);
            }
        });
    }
    if way > 0.0 {
        ui.scope_builder(place("classic-board"), |ui| {
            ui.multiply_opacity((way / COVERED).min(1.0));
            let glass = glass * ((way - COVERED) / (1.0 - COVERED)).clamp(0.0, 1.0);
            paint_liquid_glass(ui.painter(), area, panel.radius, glass, focused);
            if circle {
                freeze_ui(ui);
                board::drawer::board(ui, panel, view.state, editors, glass);
            } else {
                seen = board::drawer::board(ui, panel, view.state, editors, glass);
            }
        });
    }
    seen
}

/// The classic board, without the drawer that may cover a part of it.
fn weather_panel(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    glass: f32,
    drawer: &board::drawer::Drawer,
) -> PanelActions {
    let mut actions = PanelActions::default();
    // The window is a 1x1 off-screen host while closed, and the first frame
    // after opening can still have that size: there is nothing to lay out.
    let size = ui.max_rect().size();
    if size.x < PANEL_MIN_SIZE[0] || size.y < PANEL_MIN_SIZE[1] {
        return actions;
    }
    let layout = panel_layout(ui.max_rect());
    let header = layout.header;
    let (mut controls, city_area) = panel_header(ui, panel, header, None, drawer, &mut actions);
    controls.extend(drawer.rect);
    ui.scope(|ui| {
        drawer.cover(ui);
        classic_forecast(
            ui,
            panel,
            &layout,
            glass,
            drawer,
            &mut controls,
            &mut actions,
        );
    });
    panel_press(ui, &controls, city_area, &mut actions);
    actions
}

/// Everything below the header of the classic board.
fn classic_forecast(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    layout: &PanelLayout,
    glass: f32,
    drawer: &board::drawer::Drawer,
    controls: &mut Vec<egui::Rect>,
    actions: &mut PanelActions,
) {
    let language = &panel.settings.language;
    let header = layout.header;

    if let Some(weather) = panel.snapshot {
        controls.extend([layout.hourly, layout.daily]);
        paint_current_weather(ui.painter(), layout.current, panel.settings, weather);
        weather_strips(ui, layout, panel, weather, glass);
    } else {
        let middle = egui::pos2(
            header.center().x,
            (layout.current.top() + layout.current.bottom()) / 2.0,
        );
        let painter = ui.painter();
        draw_weather_icon_at(
            painter,
            egui::Rect::from_center_size(middle - egui::vec2(0.0, 80.0), egui::Vec2::splat(72.0)),
            WeatherIconKind::PartlyCloudy,
            Some(true),
        );
        for (offset, size, color, text) in [
            (
                -20.0,
                22.0,
                flyout_palette::PRIMARY(),
                tr(language, "Chưa có dự báo", "No forecast yet"),
            ),
            (
                12.0,
                14.0,
                flyout_palette::SECONDARY(),
                tray_status(panel.settings, panel.failed),
            ),
        ] {
            let line = single_line(painter, text, size, color, header.width());
            paint_centered(painter, middle + egui::vec2(0.0, offset), line);
        }
        let button = egui::Rect::from_center_size(
            middle + egui::vec2(0.0, 52.0),
            egui::vec2(150.0, GLASS_BUTTON_HEIGHT),
        );
        controls.push(button);
        if ui
            .put(
                button,
                egui::Button::new(tr(language, "Mở Cài đặt", "Open Settings")),
            )
            .clicked()
            && !drawer.showing
        {
            actions.open_settings = true;
        }
    }

    panel_footer(
        ui,
        panel,
        &panel.footer,
        drawer.beside(layout.footer),
        None,
        controls,
        actions,
    );
}

/// Header of both boards: refresh, city name, settings, minimize, maximize or
/// restore, close.
/// Returns the places that do not move the window, and the city name's area.
/// `scrim` goes behind the text when the board is a picture. Such a board has no
/// line with the age and source of the data; the refresh button tells them.
fn panel_header(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    header: egui::Rect,
    scrim: Option<egui::Color32>,
    drawer: &board::drawer::Drawer,
    actions: &mut PanelActions,
) -> (Vec<egui::Rect>, egui::Rect) {
    let language = &panel.settings.language;
    // Header: refresh | city (opens the city list) | the four others.
    let step = ROUND_BUTTON_SIZE + ROUND_BUTTON_GAP;
    let first = header.left() + ROUND_BUTTON_SIZE / 2.0;
    let last = header.right() - ROUND_BUTTON_SIZE / 2.0;
    let mut refresh_tip = tr(language, "Làm mới ngay", "Refresh now").to_owned();
    if scrim.is_some() && !panel.footer.is_empty() {
        refresh_tip = format!("{refresh_tip}\n{}", panel.footer);
    }
    // Maximize is temporarily removed while its glide is jerky in the
    // Circle board. The Circle board also has no Settings gear in the
    // header: its wheel already has a Settings sector.
    let circle = scrim.is_some();
    let right: Vec<(f32, RoundIcon, &str)> = if circle {
        vec![
            (
                last - step,
                RoundIcon::Minimize,
                tr(language, "Thu nhỏ xuống khay", "Minimize to tray"),
            ),
            (
                last,
                RoundIcon::Close,
                tr(language, "Đóng thời tiết", "Close weather"),
            ),
        ]
    } else {
        vec![
            (
                last - step * 2.0,
                RoundIcon::Settings,
                if drawer.showing {
                    tr(language, "Đóng Cài đặt (Esc)", "Close Settings (Esc)")
                } else {
                    tr(language, "Cài đặt", "Settings")
                },
            ),
            (
                last - step,
                RoundIcon::Minimize,
                tr(language, "Thu nhỏ xuống khay", "Minimize to tray"),
            ),
            (
                last,
                RoundIcon::Close,
                tr(language, "Đóng thời tiết", "Close weather"),
            ),
        ]
    };
    let mut buttons = vec![(first, RoundIcon::Refresh, refresh_tip.as_str())];
    buttons.extend(right);
    let clicked: Vec<bool> = buttons
        .iter()
        .map(|(x, icon, tooltip)| {
            let center = egui::pos2(*x, header.center().y);
            let button = round_button(ui, center, *icon, tooltip);
            if *icon == RoundIcon::Settings {
                if drawer.focus_gear {
                    button.request_focus();
                }
                if drawer.showing {
                    let accent = accent_border(true).to_opaque();
                    let radius = ROUND_BUTTON_SIZE / 2.0 + 1.5;
                    let ring = egui::Stroke::new(2.0_f32, accent);
                    ui.painter()
                        .circle(center, radius, accent.gamma_multiply(0.22), ring);
                }
            }
            button.clicked()
        })
        .collect();
    let refresh = clicked[0];
    let (settings, minimize, close) = if circle {
        (false, clicked[1], clicked[2])
    } else {
        (clicked[1], clicked[2], clicked[3])
    };
    // Places that do not move the window. The header buttons get a margin, so
    // a near miss is not a drag either.
    let mut controls: Vec<egui::Rect> = buttons
        .iter()
        .map(|(x, _, _)| {
            egui::Rect::from_center_size(
                egui::pos2(*x, header.center().y),
                egui::Vec2::splat(ROUND_BUTTON_SIZE + ROUND_BUTTON_GAP),
            )
        })
        .collect();
    actions.refresh = refresh;
    actions.open_settings = settings;
    actions.minimize = minimize;
    actions.maximize = false;
    actions.close = close;
    let city = single_line(
        ui.painter(),
        &panel.location,
        19.0,
        flyout_palette::PRIMARY(),
        // Centred, so both sides leave room for the chevron and the four
        // buttons on the right.
        header.width() - 2.0 * (step * 3.0 + 25.0),
    );
    let city_rect = egui::Rect::from_center_size(header.center(), city.size());
    if let Some(scrim) = scrim {
        let mut pill = city_rect.expand2(egui::vec2(16.0, 4.0));
        pill.max.x += 20.0;
        ui.painter()
            .rect_filled(pill, egui::CornerRadius::same(14), scrim);
    }
    paint_centered(ui.painter(), header.center(), city);
    // Vector chevron instead of a font glyph, so it can never render as an
    // empty square.
    let chevron = egui::pos2(city_rect.right() + 15.0, header.center().y + 1.0);
    let stroke = egui::Stroke::new(2.0_f32, flyout_palette::SECONDARY());
    // Points up while the list is open.
    let tip = if panel.cities_open { -2.5 } else { 2.5 };
    for side in [-5.0, 5.0] {
        ui.painter().line_segment(
            [
                chevron + egui::vec2(side, -tip),
                chevron + egui::vec2(0.0, tip),
            ],
            stroke,
        );
    }
    let mut city_area = city_rect.expand2(egui::vec2(6.0, 4.0));
    city_area.max.x = chevron.x + 10.0;
    if ui
        .interact(city_area, ui.id().with("panel-city"), egui::Sense::click())
        .on_hover_text(tr(language, "Chọn thành phố", "Choose a city"))
        .clicked()
    {
        actions.toggle_cities = true;
    }
    controls.push(city_area);
    (controls, city_area)
}

/// Least width of the footer with an update to offer.
const OFFER_WIDTH: f32 = 520.0;

/// Footer of both boards: an update to offer, or else `text`, if there is any.
fn panel_footer(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    text: &str,
    area: egui::Rect,
    scrim: Option<egui::Color32>,
    controls: &mut Vec<egui::Rect>,
    actions: &mut PanelActions,
) {
    let language = &panel.settings.language;
    // A new version takes the place of the text. Beside open Settings there may not
    // be room for its buttons: it comes back when they are closed.
    let update = panel.update.filter(|_| area.width() >= OFFER_WIDTH);
    if let Some((version, ready)) = update {
        controls.push(area);
        if let Some(scrim) = scrim {
            ui.painter().rect_filled(
                area.shrink2(egui::vec2(0.0, 2.0)),
                egui::CornerRadius::same(14),
                scrim,
            );
        }
        actions.update = update_banner(ui, area, version, ready, language);
    }
    let footer = single_line(
        ui.painter(),
        if update.is_none() { text } else { "" },
        11.5,
        flyout_palette::MUTED(),
        area.width(),
    );
    let shortened = footer.elided;
    if let Some(scrim) = scrim.filter(|_| footer.size().x > 1.0) {
        ui.painter().rect_filled(
            egui::Rect::from_center_size(area.center(), footer.size())
                .expand2(egui::vec2(12.0, 4.0)),
            egui::CornerRadius::same(10),
            scrim,
        );
    }
    paint_centered(ui.painter(), area.center(), footer);
    if shortened {
        // Long errors stay readable in full.
        ui.interact(area, ui.id().with("panel-footer"), egui::Sense::hover())
            .on_hover_text(text);
    }
}

/// What a press of the left button means outside the widgets.
fn panel_press(
    ui: &egui::Ui,
    controls: &[egui::Rect],
    city_area: egui::Rect,
    actions: &mut PanelActions,
) {
    // Read from the input instead of a widget below everything else: such a
    // widget would also start dragging under a pressed button.
    let pressed = ui.input(|input| {
        input
            .pointer
            .primary_pressed()
            .then(|| input.pointer.interact_pos())
            .flatten()
    });
    actions.drag = pressed.is_some_and(|point| {
        ui.max_rect().contains(point) && !controls.iter().any(|rect| rect.contains(point))
    });
    actions.pressed_beside_city = pressed.is_some_and(|point| !city_area.contains(point));
}

/// "Version 1.2.3 is available" and its buttons, centred in the footer.
fn update_banner(
    ui: &mut egui::Ui,
    footer: egui::Rect,
    version: update::Version,
    ready: bool,
    language: &str,
) -> Option<UpdateAction> {
    let (text, actions): (_, &[UpdateAction]) = if ready {
        (
            tr(language, "Đã tải xong bản", "Downloaded: version"),
            &[UpdateAction::Restart, UpdateAction::Later],
        )
    } else {
        (
            tr(language, "Có bản mới", "New version"),
            &[
                UpdateAction::Install,
                UpdateAction::Later,
                UpdateAction::ViewRelease,
            ],
        )
    };
    let text = single_line(
        ui.painter(),
        &format!("{text} {version}"),
        12.5,
        flyout_palette::PRIMARY(),
        footer.width() * 0.4,
    );
    let buttons = egui::vec2(120.0 * actions.len() as f32, 22.0);
    let width = text.size().x + 14.0 + buttons.x;
    let left = footer.center().x - width / 2.0;
    ui.painter().galley(
        egui::pos2(left, footer.center().y - text.size().y / 2.0),
        text,
        flyout_palette::PRIMARY(),
    );
    let area = egui::Rect::from_min_size(
        egui::pos2(
            left + width - buttons.x,
            footer.center().y - buttons.y / 2.0,
        ),
        buttons,
    );
    ui.scope(|ui| {
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(12.5));
        ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        ui.spacing_mut().interact_size.y = buttons.y;
        update_buttons(ui, area, actions, language)
    })
    .inner
}

fn paint_current_weather(
    painter: &egui::Painter,
    area: egui::Rect,
    settings: &Settings,
    weather: &WeatherSnapshot,
) {
    let language = &settings.language;
    let unit = settings.unit_symbol();
    let at = |x: f32, y: f32| egui::pos2(area.left() + x, area.top() + y);
    let middle = area.width() / 2.0;
    draw_weather_icon_at(
        painter,
        egui::Rect::from_center_size(at(middle, 36.0), egui::Vec2::splat(64.0)),
        weather_icon_kind(weather.weather_code, &weather.condition),
        weather.is_day,
    );
    for (y, size, color, text) in [
        (
            102.0,
            54.0,
            flyout_palette::PRIMARY(),
            format!("{}°{unit}", weather.current_temperature.round() as i64),
        ),
        (
            146.0,
            17.0,
            flyout_palette::SECONDARY(),
            condition_label(weather.weather_code, &weather.condition, language),
        ),
    ] {
        let line = single_line(painter, &text, size, color, area.width());
        paint_centered(painter, at(middle, y), line);
    }

    let metrics = [
        (
            format_optional_temperature(weather.apparent_temperature, unit),
            tr(language, "Cảm giác như", "Feels like"),
        ),
        (
            format_optional_wind(weather.wind_speed),
            tr(language, "Gió", "Wind"),
        ),
        (
            uv_label(weather.uv_index, language),
            tr(language, "Chỉ số UV", "UV index"),
        ),
        (
            format_optional_percent(weather.humidity),
            tr(language, "Độ ẩm", "Humidity"),
        ),
    ];
    // Two by two in the space left below the condition.
    let grid = egui::Rect::from_min_max(at(0.0, 168.0), area.max);
    let cell = egui::vec2(
        (grid.width() - 8.0) / 2.0,
        // Not stretched on a large board.
        ((grid.height() - 8.0) / 2.0).clamp(1.0, 130.0),
    );
    for (index, (value, label)) in metrics.into_iter().enumerate() {
        let min = grid.min
            + egui::vec2(
                (index % 2) as f32 * (cell.x + 8.0),
                (index / 2) as f32 * (cell.y + 8.0),
            );
        let rect = egui::Rect::from_min_size(min, cell);
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(12),
            flyout_palette::METRIC_FILL(),
        );
        let center = rect.center();
        draw_metric_icon(painter, center - egui::vec2(0.0, 24.0), index);
        for (offset, size, color, text) in [
            (2.0, 15.0, flyout_palette::PRIMARY(), value.as_str()),
            (21.0, 12.0, flyout_palette::MUTED(), label),
        ] {
            let line = single_line(painter, text, size, color, cell.x - 8.0);
            paint_centered(painter, center + egui::vec2(0.0, offset), line);
        }
    }
}

fn weather_strips(
    ui: &mut egui::Ui,
    layout: &PanelLayout,
    panel: &WeatherPanel<'_>,
    weather: &WeatherSnapshot,
    glass: f32,
) {
    hourly_strip(
        ui,
        layout.hourly,
        "hourly-strip",
        panel,
        weather,
        glass,
        StripDress::default(),
    );
    daily_strip(
        ui,
        layout.daily,
        "daily-strip",
        panel,
        weather,
        glass,
        (DAY_COLUMN_WIDTH, false),
    );
}

fn strip_text(
    painter: &egui::Painter,
    x: f32,
    y: f32,
    text: &str,
    size: f32,
    color: egui::Color32,
) {
    painter.text(
        egui::pos2(x, y),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(size),
        color,
    );
}

fn strip_rain_label(chance: Option<u8>) -> Option<String> {
    chance
        .filter(|chance| *chance >= 10)
        .map(|chance| format!("{chance}%"))
}

#[derive(Debug, Default, Clone, Copy)]
struct StripDress {
    /// Wide columns that fade to the colour of the coldest hour.
    gradient: bool,
    /// In a panel that has a heading and a frame already.
    framed: bool,
}

/// The next 24 hours.
fn hourly_strip(
    ui: &mut egui::Ui,
    card: egui::Rect,
    id: &str,
    panel: &WeatherPanel<'_>,
    weather: &WeatherSnapshot,
    glass: f32,
    dress: StripDress,
) {
    let language = &panel.settings.language;
    let fahrenheit = panel.settings.unit_symbol() == "F";
    let hours = hours_from_now(&weather.hourly, weather.updated_at, panel.now);
    let coldest = hours
        .iter()
        .map(|hour| hour.temperature)
        .fold(f64::MAX, f64::min);
    let shares = column_shares(
        &hours
            .iter()
            .map(|hour| hour.temperature)
            .collect::<Vec<_>>(),
    );
    let fit = (HOUR_COLUMN_WIDTH, hours.len());
    let width = strip_column_width(ui, card, id, fit, panel.motion);
    column_strip(
        ui,
        card,
        id,
        if dress.framed {
            ""
        } else {
            tr(language, "DỰ BÁO THEO GIỜ", "HOURLY FORECAST")
        },
        glass,
        (hours.len(), width),
        |painter, column, index| {
            let hour = &hours[index];
            let x = column.center().x;
            strip_text(
                painter,
                x,
                column.top() + 10.0,
                &hour.time.format("%H:%M").to_string(),
                13.0,
                flyout_palette::PRIMARY(),
            );
            draw_weather_icon_at(
                painter,
                egui::Rect::from_center_size(
                    egui::pos2(x, column.top() + 33.0),
                    egui::Vec2::splat(26.0),
                ),
                weather_icon_kind(hour.weather_code, &weather.condition),
                hour.is_day.or(weather.is_day),
            );
            if let Some(rain) = strip_rain_label(hour.precipitation_probability) {
                strip_text(
                    painter,
                    x,
                    column.top() + 53.0,
                    &rain,
                    11.0,
                    flyout_palette::RAIN(),
                );
            }
            let (top, bottom) = (column.top() + 64.0, column.bottom() - 21.0);
            painter.line_segment(
                [egui::pos2(x, top), egui::pos2(x, bottom)],
                egui::Stroke::new(1.0_f32, flyout_palette::GUIDE()),
            );
            let height = ((bottom - top) * shares[index]).max(7.0);
            if dress.gradient {
                // Down to the colour of the coldest hour.
                paint_heat_bar(
                    painter,
                    x,
                    (bottom - height, bottom),
                    12.0,
                    (hour.temperature, coldest),
                    fahrenheit,
                );
            } else {
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x - 3.5, bottom - height),
                        egui::pos2(x + 3.5, bottom),
                    ),
                    egui::CornerRadius::same(3),
                    temperature_color(hour.temperature, fahrenheit),
                );
            }
            strip_text(
                painter,
                x,
                column.bottom() - 10.0,
                &format!("{}°", hour.temperature.round() as i64),
                13.0,
                flyout_palette::PRIMARY(),
            );
        },
    );
}

/// The next ten days, in columns at least `column_width` wide. `framed` is as
/// in `StripDress`.
fn daily_strip(
    ui: &mut egui::Ui,
    card: egui::Rect,
    id: &str,
    panel: &WeatherPanel<'_>,
    weather: &WeatherSnapshot,
    glass: f32,
    (column_width, framed): (f32, bool),
) {
    let language = &panel.settings.language;
    let fahrenheit = panel.settings.unit_symbol() == "F";
    let hours = hours_from_now(&weather.hourly, weather.updated_at, panel.now);
    // Days start at the city's current date, also with cached data.
    let today = hours.first().map(|hour| hour.time.date());
    let days: Vec<_> = weather
        .daily
        .iter()
        .filter(|day| today.is_none_or(|today| day.date >= today))
        .take(weather::FORECAST_DAYS)
        .collect();
    let coldest = days
        .iter()
        .map(|day| day.temperature_min)
        .fold(f64::MAX, f64::min);
    let warmest = days
        .iter()
        .map(|day| day.temperature_max)
        .fold(f64::MIN, f64::max);
    let fit = (column_width, days.len());
    let width = strip_column_width(ui, card, id, fit, panel.motion);
    column_strip(
        ui,
        card,
        id,
        if framed {
            ""
        } else {
            tr(language, "DỰ BÁO THEO NGÀY", "DAILY FORECAST")
        },
        glass,
        (days.len(), width),
        |painter, column, index| {
            let day = days[index];
            let x = column.center().x;
            let label = if today.is_none_or(|today| today == day.date) && index == 0 {
                tr(language, "Hôm nay", "Today").to_string()
            } else {
                day_label(day.date, language)
            };
            strip_text(
                painter,
                x,
                column.top() + 10.0,
                &label,
                if column_width < DAY_COLUMN_WIDTH {
                    12.0
                } else {
                    14.0
                },
                flyout_palette::PRIMARY(),
            );
            draw_weather_icon_at(
                painter,
                egui::Rect::from_center_size(
                    egui::pos2(x, column.top() + 34.0),
                    egui::Vec2::splat(28.0),
                ),
                weather_icon_kind(day.weather_code, &weather.condition),
                Some(true),
            );
            if let Some(rain) = strip_rain_label(day.precipitation_probability) {
                strip_text(
                    painter,
                    x,
                    column.top() + 55.0,
                    &rain,
                    11.0,
                    flyout_palette::RAIN(),
                );
            }
            // The labels sit at the ends of the bar and move with it.
            let (top, bottom) = (column.top() + 81.0, column.bottom() - 19.0);
            painter.line_segment(
                [egui::pos2(x, top), egui::pos2(x, bottom)],
                egui::Stroke::new(1.0_f32, flyout_palette::GUIDE()),
            );
            const BAR_WIDTH: f32 = 8.0;
            let (from, to) =
                day_bar_span(day.temperature_min, day.temperature_max, coldest, warmest);
            let bar_top = egui::lerp(top..=bottom, from).min(bottom - BAR_WIDTH);
            let bar_bottom = egui::lerp(top..=bottom, to).max(bar_top + BAR_WIDTH);
            paint_heat_bar(
                painter,
                x,
                (bar_top, bar_bottom),
                BAR_WIDTH,
                (day.temperature_max, day.temperature_min),
                fahrenheit,
            );
            for (y, value, color) in [
                (
                    bar_top - 9.0,
                    day.temperature_max,
                    flyout_palette::PRIMARY(),
                ),
                (
                    bar_bottom + 9.0,
                    day.temperature_min,
                    flyout_palette::MUTED(),
                ),
            ] {
                strip_text(
                    painter,
                    x,
                    y,
                    &format!("{}°", value.round() as i64),
                    13.0,
                    color,
                );
            }
        },
    );
}

fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn startup_value() -> Option<String> {
    let output = hidden_command("reg.exe")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "WeatherWidget",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().find_map(|line| {
        let (_, value) = line.split_once("REG_SZ")?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn startup_enabled() -> bool {
    let Some(value) = startup_value() else {
        return false;
    };
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    value
        .to_ascii_lowercase()
        .contains(&exe.display().to_string().to_ascii_lowercase())
}

fn set_startup(enable: bool) -> Result<()> {
    let output = if enable {
        let exe = env::current_exe().context("cannot determine executable path")?;
        hidden_command("reg.exe")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "WeatherWidget",
                "/t",
                "REG_SZ",
                "/d",
            ])
            .arg(format!("\"{}\"", exe.display()))
            .arg("/f")
            .output()
    } else {
        hidden_command("reg.exe")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "WeatherWidget",
                "/f",
            ])
            .output()
    }
    .context("failed to execute registry command")?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "registry command failed{}",
            if stderr.trim().is_empty() {
                String::new()
            } else {
                format!(": {}", stderr.trim())
            }
        )
    }
}

/// Take the single-instance lock. After an update the old version gets
/// `patience` to let go of it; a normal start does not wait.
fn acquire_instance_lock(patience: Duration) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexA,
    };

    let name = b"Local\\WeatherWidget.SingleInstance\0";
    let started = Instant::now();
    loop {
        unsafe {
            let handle = CreateMutexA(std::ptr::null(), 1, name.as_ptr());
            if handle.is_null() {
                return false;
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                // Intentionally keep the handle open for the process lifetime.
                return true;
            }
            // This handle alone would keep the name in use.
            CloseHandle(handle);
        }
        if started.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn main() -> eframe::Result {
    // wgpu's DX12 backend must present through a DirectComposition visual
    // for per-pixel alpha on Windows. Its default DXGI swapchain created
    // directly from the HWND reports only CompositeAlphaMode::Opaque, so
    // transparent pixels become black even with with_transparent(true) and
    // a zero-alpha clear colour. This must be set before eframe creates
    // the wgpu instance and before any worker threads start.
    std::env::set_var("WGPU_BACKEND", "dx12");
    std::env::set_var("WGPU_DX12_PRESENTATION_SYSTEM", "Visual");

    let old_version = update::handoff_from(env::args().skip(1));
    let patience = match old_version {
        Some(pid) => {
            update::take_over(pid);
            Duration::from_secs(10)
        }
        None => Duration::ZERO,
    };
    if !acquire_instance_lock(patience) {
        return Ok(());
    }

    let paths = app_paths();

    // Preflight the renderer before eframe creates its own wgpu instance.
    // A build without any wgpu backend feature panics inside
    // wgpu::Instance::new, and a machine without a DX12 adapter would fail
    // later with no visible window (release builds have no console), so
    // check explicitly, log what was found, and fall back to Vulkan only
    // when DX12 has no adapter. Vulkan keeps the app usable but cannot
    // present through a DirectComposition visual, so windows may lose
    // their transparent corners in that fallback.
    let enabled_backends = wgpu::Instance::enabled_backend_features();
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::from_env_or_default()
    });
    let dx12_adapters = instance.enumerate_adapters(wgpu::Backends::DX12);
    let renderer_description = if !dx12_adapters.is_empty() {
        format!(
            "wgpu DX12 DirectComposition visual ({} DX12 adapter(s), enabled backends: {enabled_backends:?})",
            dx12_adapters.len()
        )
    } else {
        let vulkan_adapters = instance.enumerate_adapters(wgpu::Backends::VULKAN);
        if vulkan_adapters.is_empty() {
            append_log(
                &paths.log,
                &format!(
                    "fatal: no DX12 or Vulkan wgpu adapter available (enabled backends: {enabled_backends:?}); app cannot start"
                ),
            );
            return Ok(());
        }
        std::env::set_var("WGPU_BACKEND", "vulkan");
        format!(
            "wgpu Vulkan fallback (no DX12 adapter, {} Vulkan adapter(s), enabled backends: {enabled_backends:?}); window transparency may not work",
            vulkan_adapters.len()
        )
    };
    drop(instance);
    append_log(
        &paths.log,
        &format!("app startup: process starting; renderer={renderer_description}"),
    );
    let panic_log = paths.log.clone();
    std::panic::set_hook(Box::new(move |panic| {
        let location = panic
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown location".into());
        let message = panic
            .payload()
            .downcast_ref::<&str>()
            .map(|message| (*message).to_string())
            .or_else(|| panic.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic payload".into());
        append_log(&panic_log, &format!("fatal panic at {location}: {message}"));
    }));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            // Root window doubles as the flyout when open and as a 1x1
            // off-screen host when closed. It must remain visible to the OS
            // so eframe keeps servicing deferred child viewports and widget
            // commands; Visible(false) caused child windows to disappear and
            // Exit to remain queued.
            .with_position(HOST_HIDDEN_POSITION)
            .with_inner_size(HOST_HIDDEN_SIZE)
            .with_min_inner_size(HOST_HIDDEN_SIZE)
            // Sizing and maximizing are done by `main_drag_proc` and
            // `App::set_maximized`. With the usual style Windows would also
            // snap and maximize the window by itself.
            .with_resizable(false)
            .with_maximize_button(false)
            .with_decorations(false)
            .with_transparent(true)
            // Normal, not always-on-top: the open board has a taskbar
            // button, clicking another app pushes it behind that app, and
            // clicking the taskbar/tray icon brings it back. Only the
            // temporary hover popup, context menu and city dropdown stay
            // topmost.
            .with_window_level(egui::viewport::WindowLevel::Normal)
            // Empty: `set_window_icon` sets ours instead of egui's.
            .with_icon(egui::IconData::default())
            // `set_taskbar_button` adds it while the weather window is open.
            .with_taskbar(false)
            .with_active(false)
            .with_visible(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    let log_path = paths.log.clone();
    let result = eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, paths)))),
    );
    if let Err(error) = &result {
        // Release builds run without a console, so an eframe/wgpu startup
        // error would otherwise vanish and look like "the app did not open".
        append_log(
            &log_path,
            &format!("fatal: eframe run_native failed: {error}"),
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_window_is_landscape_and_fits_the_work_area() {
        // 2560x1440 at 125%.
        assert_eq!(flyout_size((0.0, 0.0, 2048.0, 1104.0)), (840.0, 480.0));
        // 1366x768 at 150% still fits.
        let (width, height) = flyout_size((0.0, 0.0, 910.0, 464.0));
        assert_eq!((width, height), (840.0, 448.0));
        let (width, height) = flyout_size((0.0, 0.0, 700.0, 620.0));
        assert_eq!((width, height), (684.0, 480.0));

        let card = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(840.0, 480.0));
        let layout = panel_layout(card);
        let parts = [
            layout.header,
            layout.current,
            layout.hourly,
            layout.daily,
            layout.footer,
        ];
        for (index, part) in parts.iter().enumerate() {
            assert!(card.contains_rect(*part) && part.is_positive());
            for other in &parts[index + 1..] {
                assert!(!part.intersect(*other).is_positive());
            }
        }
        assert!(layout.hourly.left() > layout.current.right());
        assert!(layout.daily.top() > layout.hourly.bottom());
    }

    #[test]
    fn chosen_board_size_fits_the_work_area() {
        let wide = (0.0, 0.0, 2048.0, 1104.0);
        assert_eq!(board_size(wide, None), (840.0, 480.0));
        assert_eq!(board_size(wide, Some((1200.0, 700.0))), (1200.0, 700.0));
        assert_eq!(board_size(wide, Some((3000.0, 2000.0))), (2048.0, 1104.0));
        assert_eq!(board_size(wide, Some((100.0, 100.0))), WINDOW_MIN_SIZE);
        // The whole of a small screen, also when that is less than the minimum.
        let small = (0.0, 0.0, 640.0, 400.0);
        assert_eq!(board_size(small, Some((900.0, 500.0))), (640.0, 400.0));
    }

    /// What `App::put_main_window` does with rectangles in points.
    #[test]
    fn board_glides_to_the_work_area_and_back() {
        let radius = |maximized| board_radius(maximized) as f64;
        for (work, scale) in [
            ((0.0, 0.0, 2048.0, 1104.0), 1.25),
            ((-1536.0, 40.0, 0.0, 864.0), 1.0),
            ((0.0, 0.0, 1280.0, 680.0), 1.5),
        ] {
            let full = [
                work.0,
                work.1,
                work.2 - work.0,
                work.3 - work.1,
                radius(true),
            ];
            for size in [WINDOW_MIN_SIZE, (840.0, 480.0), (1200.0, 640.0)] {
                let (width, height) = board_size(work, Some(size));
                let (left, top) = (work.0 + 30.0, work.3 - height - 20.0);
                let home = [left, top, width, height, radius(false)];
                for (from, to) in [(home, full), (full, home)] {
                    let glide = motion::Glide::new(from, to, 7.0, motion::BOARD_SECONDS);
                    assert_eq!(glide.at(7.0), from);
                    let mut before = from;
                    for step in 1..=90 {
                        let now = 7.0 + step as f64 / 180.0;
                        let shape = glide.at(now);
                        for index in 0..5 {
                            // Always on, never back, never past the end.
                            let (last, here) = (before[index], shape[index]);
                            assert!((here - last) * (to[index] - from[index]) >= 0.0);
                            assert!((to[index] - here) * (to[index] - from[index]) >= 0.0);
                            let step = (here - last).abs();
                            let way = (to[index] - from[index]).abs();
                            assert!(step <= way * 0.08 + 1e-6, "{step} of {way}");
                        }
                        // The window has room for the board on the whole way.
                        for index in [2, 3] {
                            let room = (glide.largest(index) * scale).round();
                            assert!((shape[index] * scale).round() <= room);
                        }
                        before = shape;
                    }
                    assert_eq!(before, to);
                    assert!(glide.done(7.0 + motion::BOARD_SECONDS as f64 + 0.02) && !glide.done(7.0 + 0.2));
                }
            }
        }
    }

    /// Clicks on maximize that come faster than the way takes: no jump at any
    /// of them, and in the end exactly the place of the last one.
    #[test]
    fn quick_clicks_on_maximize_do_not_lose_the_place() {
        let home = [604.0, 312.0, 840.0, 480.0, 22.0];
        let full = [0.0, 0.0, 2048.0, 1104.0, 0.0];
        for clicks in 1..=9 {
            let mut now = 3.0;
            let mut glide = motion::Glide::new(home, home, now, 0.0);
            let mut goal = home;
            for click in 0..clicks {
                goal = if click % 2 == 0 { full } else { home };
                let here = glide.at(now);
                glide = motion::Glide::new(here, goal, now, motion::BOARD_SECONDS);
                assert_eq!(glide.at(now), here);
                now += 0.02 + 0.035 * (click % 3) as f64;
            }
            assert_eq!(glide.at(now + motion::BOARD_SECONDS as f64 + 0.01), goal, "{clicks}");
        }
    }

    #[test]
    fn window_place_survives_a_damaged_file() {
        let folder = test_folder("window-place");
        let path = folder.join("window.toml");
        assert_eq!(BoardPlace::load(&path), BoardPlace::default());
        let place = BoardPlace {
            corner: Some((-1536.5, 12.0)),
            size: Some((901.6, 500.0)),
        };
        place.save(&path).unwrap();
        place.save(&path).unwrap();
        assert_eq!(BoardPlace::load(&path), place);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        for (text, corner) in [
            ("corner = [1.0", None),
            ("", None),
            ("corner = [5.0, 6.0]", Some((5.0, 6.0))),
            ("corner = [nan, 6.0]\nsize = [0.0, -4.0]", None),
        ] {
            fs::write(&path, text).unwrap();
            let place = BoardPlace::load(&path);
            assert_eq!((place.corner, place.size), (corner, None), "{text}");
        }
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn edges_and_corners_of_the_board_can_be_gripped() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
        };
        // 840x480 points at 125 %.
        let size = (1050, 600);
        for (point, grip) in [
            ((0, 300), Some(HTLEFT)),
            ((1049, 300), Some(HTRIGHT)),
            ((500, 3), Some(HTTOP)),
            ((500, 599), Some(HTBOTTOM)),
            ((1, 1), Some(HTTOPLEFT)),
            ((1040, 8), Some(HTTOPRIGHT)),
            ((10, 590), Some(HTBOTTOMLEFT)),
            ((1036, 586), Some(HTBOTTOMRIGHT)),
            ((500, 300), None),
            ((12, 300), None),
        ] {
            assert_eq!(edge_grip(size, point, 1.25), grip, "{point:?}");
        }
        // The buttons of the header and the footer stay free.
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (width, height) in [WINDOW_MIN_SIZE, (840.0, 480.0), (2048.0, 1104.0)] {
                let card = egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width as f32, height as f32),
                );
                let layout = panel_layout(card);
                let pixels = |value: f32| (value as f64 * scale).round() as i32;
                let size = (pixels(card.width()), pixels(card.height()));
                let button = egui::Rect::from_center_size(
                    layout.header.right_center() - egui::vec2(ROUND_BUTTON_SIZE / 2.0, 0.0),
                    egui::Vec2::splat(ROUND_BUTTON_SIZE),
                );
                for place in [button.right_top(), button.min, layout.footer.left_center()] {
                    let point = (pixels(place.x), pixels(place.y));
                    assert_eq!(edge_grip(size, point, scale), None, "{place:?}");
                }
            }
        }
    }

    #[test]
    fn dragged_edges_stop_at_the_minimum_and_at_the_screen() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT,
        };
        let area = [0, 0, 2560, 1380];
        let least = (875, 525);
        let sized = |rect, side| sized_rect(rect, side, area, least);
        // Within the limits nothing changes.
        let free = [100, 100, 1300, 800];
        for side in [WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_BOTTOMRIGHT] {
            assert_eq!(sized(free, side), free);
        }
        // Too small: the edge that is held does not move.
        assert_eq!(sized([1200, 100, 1300, 800], WMSZ_LEFT)[0], 1300 - 875);
        assert_eq!(sized([100, 100, 150, 800], WMSZ_RIGHT)[2], 100 + 875);
        assert_eq!(
            sized([1290, 790, 1300, 800], WMSZ_TOPLEFT),
            [1300 - 875, 800 - 525, 1300, 800]
        );
        // Too large: it ends at the work area.
        assert_eq!(sized([-40, -9, 1300, 800], WMSZ_TOPLEFT), [0, 0, 1300, 800]);
        assert_eq!(
            sized([100, 100, 2700, 1440], WMSZ_BOTTOMRIGHT),
            [100, 100, 2560, 1380]
        );
        // Never smaller than allowed, not even at the edge of the screen.
        let sized = sized([2000, 100, 2700, 800], WMSZ_RIGHT);
        assert_eq!(sized[2], 2000 + 875);
    }

    /// The real sizing loop of Windows on a window like ours, but one that
    /// nobody can see or click. It takes about a second:
    /// `cargo test native_sizing -- --ignored`
    #[test]
    #[ignore = "opens an invisible window"]
    fn native_sizing_works_without_a_frame_and_takes_the_blur_along() {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        unsafe extern "system" fn procedure(
            hwnd: HWND,
            message: u32,
            wparam: usize,
            lparam: isize,
        ) -> isize {
            if message == WM_NCCALCSIZE && wparam != 0 {
                // As winit does it for a window without a frame.
                return 0;
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        unsafe fn window() -> HWND {
            let class: Vec<u16> = "WeatherWidgetSizingTest\0".encode_utf16().collect();
            let mut description: WNDCLASSW = std::mem::zeroed();
            description.lpfnWndProc = Some(procedure);
            description.lpszClassName = class.as_ptr();
            RegisterClassW(&description);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_CAPTION | WS_BORDER | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPSIBLINGS,
                200,
                150,
                300,
                200,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            hwnd
        }
        unsafe fn pump(ms: u64) {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        unsafe fn place(hwnd: HWND) -> [i32; 4] {
            let mut rect: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut rect);
            [rect.left, rect.top, rect.right, rect.bottom]
        }

        unsafe {
            let (hwnd, blur) = (window(), window());
            assert_ne!(
                windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(main_drag_proc), 1, 0),
                0
            );
            FLYOUT_BACKDROP_HWND.store(blur as usize, Ordering::SeqCst);

            // Moving and sizing in one step.
            let rect = [220, 160, 220 + 500, 160 + 320];
            *MAIN_PLACE.lock().unwrap() = Some((rect, [500, 320]));
            PostMessageW(hwnd, MAIN_PLACE_MESSAGE, 0, 0);
            pump(60);
            assert_eq!((place(hwnd), place(blur)), (rect, rect));

            // On the way to another size the window is larger than the board, and
            // the blur lies behind the board only.
            let room = [200, 150, 200 + 700, 150 + 400];
            for size in [[520, 330], [640, 390]] {
                *MAIN_PLACE.lock().unwrap() = Some((room, size));
                PostMessageW(hwnd, MAIN_PLACE_MESSAGE, 0, 0);
                pump(60);
                assert_eq!(place(hwnd), room);
                assert_eq!(place(blur), [200, 150, 200 + size[0], 150 + size[1]]);
            }
            *MAIN_PLACE.lock().unwrap() = Some((rect, [500, 320]));
            PostMessageW(hwnd, MAIN_PLACE_MESSAGE, 0, 0);
            pump(60);
            assert_eq!((place(hwnd), place(blur)), (rect, rect));

            // Grips only while the board may be sized.
            let corner = (rect[2] - 3) as u16 as u32 | ((rect[3] - 3) as u32) << 16;
            let hit = || SendMessageW(hwnd, WM_NCHITTEST, 0, corner as isize) as u32;
            assert_eq!(hit(), HTCLIENT);
            MAIN_SIZABLE.store(true, Ordering::SeqCst);
            assert_eq!(hit(), HTBOTTOMRIGHT);

            // The loop asks for the pressed button of this thread only.
            let mut keys = [0u8; 256];
            GetKeyboardState(keys.as_mut_ptr());
            keys[1] = 0x80;
            SetKeyboardState(keys.as_ptr());
            let target = hwnd as usize;
            let seen = std::thread::spawn(move || {
                let hwnd = target as HWND;
                let mut seen = false;
                for _ in 0..8 {
                    std::thread::sleep(Duration::from_millis(40));
                    seen |= MAIN_IN_HAND.load(Ordering::SeqCst);
                    PostMessageW(hwnd, WM_MOUSEMOVE, 1, 0);
                }
                PostMessageW(hwnd, WM_LBUTTONUP, 0, 0);
                seen
            });
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            PostMessageW(
                hwnd,
                WM_NCLBUTTONDOWN,
                HTBOTTOMRIGHT as usize,
                corner as isize,
            );
            pump(600);
            keys[1] = 0;
            SetKeyboardState(keys.as_ptr());
            assert!(seen.join().unwrap(), "the sizing loop did not start");
            assert!(!MAIN_IN_HAND.load(Ordering::SeqCst));
            // It was smaller than allowed, so the loop made it larger.
            let after = place(hwnd);
            assert_eq!([after[0], after[1]], [rect[0], rect[1]]);
            assert!(after[2] - after[0] >= WINDOW_MIN_SIZE.0 as i32, "{after:?}");
            assert!(after[3] - after[1] >= WINDOW_MIN_SIZE.1 as i32, "{after:?}");
            assert_eq!(place(blur), after);
            let dropped = MAIN_DROPPED_AT.lock().unwrap().take();
            assert_eq!(dropped, Some((after, true)));
            // Nothing is left of the borrowed frame.
            assert_eq!(GetWindowLongPtrW(hwnd, GWL_STYLE), style);
            println!("sized to {after:?}");

            MAIN_SIZABLE.store(false, Ordering::SeqCst);
            FLYOUT_BACKDROP_HWND.store(0, Ordering::SeqCst);
            DestroyWindow(hwnd);
            DestroyWindow(blur);
        }
    }

    #[test]
    fn tray_click_raises_a_covered_window_instead_of_closing_it() {
        // Closed or minimized: open, whatever is in front.
        assert_eq!(tray_click_action(false, false), TrayClickAction::Open);
        assert_eq!(tray_click_action(false, true), TrayClickAction::Open);
        // Open but another app covers it: bring it back, do not close it.
        assert_eq!(tray_click_action(true, false), TrayClickAction::Raise);
        // Open and already in front: toggle closed.
        assert_eq!(tray_click_action(true, true), TrayClickAction::Close);
    }

    #[test]
    fn foreground_note_ignores_taskbar_and_temporary_surfaces() {
        assert_eq!(
            foreground_note(true, WINDOW_TITLE, "Window Class"),
            ForegroundNote::Weather
        );
        // Context menu / hidden tray window: keep the previous state.
        assert_eq!(
            foreground_note(true, CONTEXT_MENU_TITLE, "Window Class"),
            ForegroundNote::Ignore
        );
        assert_eq!(
            foreground_note(true, "", "Window Class"),
            ForegroundNote::Ignore
        );
        // Clicking the tray itself makes the taskbar foreground first.
        assert_eq!(
            foreground_note(false, "", "Shell_TrayWnd"),
            ForegroundNote::Ignore
        );
        assert_eq!(
            foreground_note(false, "", "NotifyIconOverflowWindow"),
            ForegroundNote::Ignore
        );
        // The Windows 11 hidden-icons flyout.
        assert_eq!(
            foreground_note(
                false,
                "System tray overflow window.",
                "TopLevelWindowForOverflowXamlIsland"
            ),
            ForegroundNote::Ignore
        );
        // A real other app.
        assert_eq!(
            foreground_note(false, "Discord", "Chrome_WidgetWin_1"),
            ForegroundNote::Other
        );
    }

    #[test]
    fn day_bars_run_from_high_to_low_on_a_shared_scale() {
        // Week from 8 to 20 degrees.
        assert_eq!(day_bar_span(8.0, 20.0, 8.0, 20.0), (0.0, 1.0));
        assert_eq!(day_bar_span(11.0, 17.0, 8.0, 20.0), (0.25, 0.75));
        // A warmer day sits higher, a wider day is longer.
        let cool = day_bar_span(8.0, 14.0, 8.0, 20.0);
        let warm = day_bar_span(12.0, 18.0, 8.0, 20.0);
        assert!(warm.0 < cool.0 && warm.1 < cool.1);
        let wide = day_bar_span(9.0, 19.0, 8.0, 20.0);
        assert!(wide.1 - wide.0 > cool.1 - cool.0);
        // Same shares in Fahrenheit.
        let (top, bottom) = day_bar_span(51.8, 62.6, 46.4, 68.0);
        assert!((top - 0.25).abs() < 1e-5 && (bottom - 0.75).abs() < 1e-5);
        // Swapped or identical values stay inside the scale.
        assert_eq!(day_bar_span(17.0, 11.0, 8.0, 20.0), (0.25, 0.75));
        assert_eq!(day_bar_span(15.0, 15.0, 15.0, 15.0), (0.0, 0.0));
    }

    pub(crate) fn panel_snapshot(fahrenheit: bool) -> WeatherSnapshot {
        let unit = |celsius: f64| {
            if fahrenheit {
                celsius * 1.8 + 32.0
            } else {
                celsius
            }
        };
        let mut hourly = test_hours(24);
        for (index, hour) in hourly.iter_mut().enumerate() {
            hour.temperature = unit(16.0 - 4.0 * (index as f64 / 4.0).sin());
            hour.precipitation_probability = Some((index * 9 % 101) as u8);
            hour.weather_code = Some([0, 2, 3, 61, 95][index % 5]);
            hour.is_day = Some(index > 10);
        }
        let first = hourly[0].time.date();
        let daily = [
            (13.0, 19.0),
            (10.0, 17.0),
            (-12.0, -11.0),
            (9.0, 21.0),
            (15.0, 15.2),
            (24.0, 39.0),
            (12.0, 20.0),
            (14.0, 22.0),
            // The extremes of all ten days are among the hidden ones.
            (-15.0, 5.0),
            (25.0, 42.0),
        ]
        .iter()
        .enumerate()
        .map(|(index, (low, high))| weather::DailyForecast {
            date: first + chrono::Duration::days(index as i64),
            temperature_max: unit(*high),
            temperature_min: unit(*low),
            precipitation_probability: Some((index * 20).min(100) as u8),
            humidity: None,
            wind_speed: None,
            sunrise: None,
            sunset: None,
            weather_code: Some([61, 2, 0, 3, 45, 95, 71, 1, 80, 96][index]),
            uv_index_max: None,
        })
        .collect();
        WeatherSnapshot {
            city: "Hanoi".into(),
            requested_city: "Hanoi".into(),
            requested_country: "Vietnam".into(),
            requested_latitude: None,
            requested_longitude: None,
            timezone: "Asia/Bangkok".into(),
            temperature_unit: if fahrenheit { "fahrenheit" } else { "celsius" }.into(),
            updated_at: chrono::Utc::now(),
            current_temperature: unit(-12.0),
            condition: "Thunderstorm with hail".into(),
            humidity: Some(100),
            wind_speed: Some(110.0),
            weather_code: Some(96),
            apparent_temperature: Some(unit(-15.0)),
            uv_index: Some(4.0),
            is_day: Some(true),
            wind_direction: Some(45.0),
            utc_offset_seconds: None,
            hourly,
            daily,
        }
    }

    fn run_panel(
        ctx: &egui::Context,
        size: egui::Vec2,
        panel: &WeatherPanel<'_>,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    apply_liquid_glass_visuals(ui);
                    weather_panel(ui, panel, 1.0, &Default::default());
                });
        })
    }

    pub(crate) fn lato_context(scale: f32) -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "Lato".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/Lato-Regular.ttf")).into(),
        );
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "Lato".to_owned());
        ctx.set_fonts(fonts);
        ctx.set_pixels_per_point(scale);
        ctx
    }

    /// Visible part and clip of every text on the panel.
    pub(crate) fn panel_texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect, egui::Rect)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if !text.galley.text().is_empty() => Some((
                    text.galley.text().to_owned(),
                    text.visual_bounding_rect(),
                    clipped.clip_rect,
                )),
                _ => None,
            })
            .filter(|(_, rect, clip)| rect.intersect(*clip).is_positive())
            .collect()
    }

    #[test]
    fn main_window_text_is_never_cut_or_overlapping() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            for (language, fahrenheit) in [("vi", false), ("en", true), ("vi", true)] {
                for size in [egui::vec2(840.0, 480.0), egui::vec2(840.0, 448.0)] {
                    let settings = Settings {
                        city: "Hanoi".into(),
                        language: language.into(),
                        temperature_unit: if fahrenheit { "fahrenheit" } else { "celsius" }.into(),
                        ..Settings::default()
                    };
                    let snapshot = panel_snapshot(fahrenheit);
                    let panel = WeatherPanel {
                        settings: &settings,
                        snapshot: Some(&snapshot),
                        location: "Thành phố Hồ Chí Minh".into(),
                        footer: "Cập nhật 2026-12-25 20:20 • Open-Meteo".into(),
                        failed: false,
                        cities_open: false,
                        maximized: false,
                        radius: board_radius(false),
                        motion: false,
                        update: None,
                        now: snapshot.updated_at,
                    };
                    let ctx = lato_context(scale);
                    for _ in 0..2 {
                        run_panel(&ctx, size, &panel, Vec::new());
                    }
                    let output = run_panel(&ctx, size, &panel, Vec::new());
                    let texts = panel_texts(&output);
                    // The first seven of the ten days show without scrolling.
                    let highs = snapshot
                        .daily
                        .iter()
                        .take(8)
                        .filter(|day| {
                            let label = format!("{}°", day.temperature_max.round() as i64);
                            texts.iter().any(|(text, ..)| *text == label)
                        })
                        .count();
                    assert_eq!(highs, 7);
                    for (index, (text, rect, clip)) in texts.iter().enumerate() {
                        assert!(
                            clip.expand(0.6).contains_rect(*rect),
                            "{language} {scale}: '{text}' {rect:?} cut by {clip:?}"
                        );
                        assert!(!text.contains('…'), "'{text}' shortened");
                        for (other, other_rect, _) in &texts[index + 1..] {
                            let overlap = rect.intersect(*other_rect);
                            assert!(
                                !(overlap.width() > 1.0 && overlap.height() > 1.0),
                                "{language} {scale}: '{text}' {rect:?} over '{other}' {other_rect:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cache_from_before_the_city_clock_still_loads() {
        let mut snapshot = panel_snapshot(false);
        snapshot.utc_offset_seconds = Some(32_400);
        let mut cache = serde_json::to_value(&snapshot).unwrap();
        let read = |cache: &serde_json::Value| -> WeatherSnapshot {
            serde_json::from_value(cache.clone()).unwrap()
        };
        assert_eq!(read(&cache).utc_offset_seconds, Some(32_400));
        cache.as_object_mut().unwrap().remove("utc_offset_seconds");
        let old = read(&cache);
        assert_eq!(old.utc_offset_seconds, None);
        assert_eq!(old.hourly.len(), snapshot.hourly.len());
        // Its clock is that of the first hour of the forecast.
        let clock = old.city_time(old.updated_at);
        let first = old.hourly[0].time;
        assert!(clock >= first && clock < first + chrono::Duration::hours(1));
    }

    #[test]
    fn main_window_handles_long_and_missing_data() {
        let settings = Settings {
            city: "X".into(),
            ..Settings::default()
        };
        let snapshot = panel_snapshot(false);
        let mut stale = snapshot.clone();
        stale.updated_at -= chrono::Duration::days(3);
        let mut empty = snapshot.clone();
        empty.hourly.clear();
        empty.daily.clear();
        let ctx = lato_context(1.25);
        for snapshot in [None, Some(&snapshot), Some(&stale), Some(&empty)] {
            // Including the hidden 1x1 host and sizes seen while resizing.
            for size in [
                egui::vec2(0.8, 0.8),
                egui::vec2(840.0, 0.8),
                egui::vec2(0.8, 480.0),
                egui::vec2(PANEL_MIN_SIZE[0], PANEL_MIN_SIZE[1]),
                egui::vec2(840.0, 480.0),
                egui::vec2(600.0, 420.0),
            ] {
                let panel = WeatherPanel {
                    settings: &settings,
                    snapshot,
                    location: "Tên thành phố rất dài ".repeat(8),
                    footer: "Không tải được thời tiết: lỗi kết nối ".repeat(8),
                    failed: false,
                    cities_open: false,
                    maximized: false,
                    radius: board_radius(false),
                    motion: false,
                    update: None,
                    now: chrono::Utc::now(),
                };
                run_panel(&ctx, size, &panel, Vec::new());
                let output = run_panel(&ctx, size, &panel, Vec::new());
                for (text, rect, _) in panel_texts(&output) {
                    if text.contains("Tên") || text.contains("Không tải") {
                        assert!(rect.left() >= 0.0 && rect.right() <= size.x);
                    }
                }
            }
        }
    }

    #[test]
    fn mouse_wheel_scrolls_the_hours_to_the_end() {
        let settings = Settings {
            city: "Hanoi".into(),
            ..Settings::default()
        };
        let snapshot = panel_snapshot(false);
        let panel = WeatherPanel {
            settings: &settings,
            snapshot: Some(&snapshot),
            location: "Hà Nội".into(),
            footer: String::new(),
            failed: false,
            cities_open: false,
            maximized: false,
            radius: board_radius(false),
            motion: false,
            update: None,
            now: snapshot.updated_at,
        };
        let size = egui::vec2(840.0, 480.0);
        let ctx = lato_context(1.25);
        let pointer = panel_layout(egui::Rect::from_min_size(egui::Pos2::ZERO, size))
            .hourly
            .center();
        let shows = |output: &egui::FullOutput, label: &str| {
            panel_texts(output).iter().any(|(text, ..)| text == label)
        };
        run_panel(&ctx, size, &panel, vec![egui::Event::PointerMoved(pointer)]);
        let mut output = run_panel(&ctx, size, &panel, Vec::new());
        // 24 hours from 20:00: the last column is 19:00.
        assert!(shows(&output, "20:00") && !shows(&output, "19:00"));
        for _ in 0..40 {
            output = run_panel(
                &ctx,
                size,
                &panel,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -3.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(shows(&output, "19:00") && !shows(&output, "20:00"));
        // The days did not move.
        assert!(shows(&output, "T6") || shows(&output, "Hôm nay"));
    }

    #[test]
    fn all_ten_days_can_be_reached_by_wheel_and_drag() {
        for (language, fahrenheit) in [("vi", false), ("en", true)] {
            for wheel in [true, false] {
                let settings = Settings {
                    city: "Hanoi".into(),
                    language: language.into(),
                    temperature_unit: if fahrenheit { "fahrenheit" } else { "celsius" }.into(),
                    ..Settings::default()
                };
                let snapshot = panel_snapshot(fahrenheit);
                let panel = WeatherPanel {
                    settings: &settings,
                    snapshot: Some(&snapshot),
                    location: "Hà Nội".into(),
                    footer: String::new(),
                    failed: false,
                    cities_open: false,
                    maximized: false,
                    radius: board_radius(false),
                    motion: false,
                    update: None,
                    now: snapshot.updated_at,
                };
                let size = egui::vec2(840.0, 480.0);
                let ctx = lato_context(1.25);
                let card = panel_layout(egui::Rect::from_min_size(egui::Pos2::ZERO, size)).daily;
                let pointer = card.center();
                let [moved, press, release] = click_events(pointer);
                for _ in 0..5 {
                    run_panel(&ctx, size, &panel, Vec::new());
                }
                run_panel(&ctx, size, &panel, vec![moved]);
                let mut seen = std::collections::BTreeSet::new();
                let mut look = |output: &egui::FullOutput| {
                    let mut days = Vec::new();
                    for (text, rect, clip) in panel_texts(output) {
                        let whole = clip.expand(0.6).contains_rect(rect);
                        if !card.contains(rect.center()) || !whole {
                            continue;
                        }
                        if text.contains('/') || text == tr(language, "Hôm nay", "Today") {
                            days.push(text.clone());
                        }
                        seen.insert(text);
                    }
                    days
                };
                let first = look(&run_panel(&ctx, size, &panel, Vec::new()));
                assert_eq!(first.len(), 7, "{first:?}");
                if !wheel {
                    run_panel(&ctx, size, &panel, vec![press]);
                }
                let mut last = Vec::new();
                for step in 1..=40 {
                    let event = if wheel {
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, -1.0),
                            modifiers: egui::Modifiers::NONE,
                        }
                    } else {
                        egui::Event::PointerMoved(pointer - egui::vec2(step as f32 * 8.0, 0.0))
                    };
                    last = look(&run_panel(&ctx, size, &panel, vec![event]));
                }
                run_panel(&ctx, size, &panel, vec![release]);
                assert_eq!(last.len(), 7, "{last:?}");
                for (index, day) in snapshot.daily.iter().enumerate() {
                    let label = if index == 0 {
                        tr(language, "Hôm nay", "Today").to_string()
                    } else {
                        day_label(day.date, language)
                    };
                    for text in [
                        label,
                        format!("{}°", day.temperature_max.round() as i64),
                        format!("{}°", day.temperature_min.round() as i64),
                    ] {
                        assert!(seen.contains(&text), "{language}: '{text}' never shown");
                    }
                }
                assert!(last.contains(&day_label(snapshot.daily[9].date, language)));
            }
        }
    }

    #[test]
    fn day_labels_tell_the_same_weekday_apart() {
        let date = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_ne!(day_label(date(20), "vi"), day_label(date(27), "vi"));
        assert!(day_label(date(27), "vi").ends_with(" 27/12"));
        assert_eq!(day_label(date(27), "en"), "Sun 12/27");
    }

    #[test]
    fn old_seven_day_cache_is_read_and_shown_without_empty_columns() {
        let folder = test_folder("seven-days");
        let cache = folder.join("weather.json");
        let mut old = panel_snapshot(false);
        old.daily.truncate(7);
        save_cache(&cache, &old).unwrap();
        let settings = Settings {
            city: "Hanoi".into(),
            country: "Vietnam".into(),
            ..Settings::default()
        };
        let snapshot = load_city_cache(&cache, &settings).expect("old cache is still valid");
        assert_eq!(snapshot.daily.len(), 7);
        let panel = WeatherPanel {
            settings: &settings,
            snapshot: Some(&snapshot),
            location: "Hà Nội".into(),
            footer: String::new(),
            failed: false,
            cities_open: false,
            maximized: false,
            radius: board_radius(false),
            motion: false,
            update: None,
            now: snapshot.updated_at,
        };
        let size = egui::vec2(840.0, 480.0);
        let ctx = lato_context(1.25);
        run_panel(&ctx, size, &panel, Vec::new());
        let texts = panel_texts(&run_panel(&ctx, size, &panel, Vec::new()));
        let labels: Vec<_> = snapshot.daily[1..]
            .iter()
            .map(|day| day_label(day.date, &settings.language))
            .collect();
        assert!(labels
            .iter()
            .all(|label| texts.iter().any(|(text, ..)| text == label)));
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn weather_icons_follow_code_then_condition_text() {
        assert_eq!(weather_icon_kind(Some(0), "Cloudy"), WeatherIconKind::Clear);
        assert_eq!(weather_icon_kind(Some(61), "Clear"), WeatherIconKind::Rain);
        assert_eq!(
            weather_icon_kind(None, "Thunderstorm with hail"),
            WeatherIconKind::Thunderstorm
        );
        assert_eq!(weather_icon_kind(None, "Fog"), WeatherIconKind::Fog);
    }

    #[test]
    fn uv_label_matches_reference_style() {
        assert_eq!(uv_label(Some(0.0), "en"), "0 Low");
        assert_eq!(uv_label(Some(7.4), "en"), "7 High");
        assert_eq!(uv_label(None, "en"), "--");
    }

    #[test]
    fn settings_are_normalized() {
        let mut settings = Settings {
            city: "  Ho Chi Minh City  ".into(),
            timezone: "  Asia/Ho_Chi_Minh  ".into(),
            temperature_unit: "F".into(),
            refresh_minutes: 1,
            ..Settings::default()
        };
        let warnings = settings.normalize();
        assert_eq!(settings.city, "Ho Chi Minh City");
        assert_eq!(settings.timezone, "Asia/Ho_Chi_Minh");
        assert_eq!(settings.temperature_unit, "fahrenheit");
        assert_eq!(settings.refresh_minutes, 5);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn new_settings_do_not_assume_a_default_city() {
        assert!(Settings::default().city.is_empty());
    }

    #[test]
    fn place_names_in_settings_follow_the_selected_language() {
        assert_eq!(display_place_name("Thành phố Hà Nội", "en"), "Hanoi");
        assert_eq!(display_place_name("Hanoi", "vi"), "Thành phố Hà Nội");
        assert_eq!(display_place_name("Việt Nam", "en"), "Vietnam");
    }

    #[test]
    fn city_search_dispatches_query_with_a_generation() {
        let (tx, rx) = mpsc::channel();
        let mut editor = SettingsEditor::default();

        begin_city_search(
            &mut editor,
            EditorPlace::Settings,
            "Hanoi".into(),
            &tx,
            "en",
        );

        match rx.try_recv().unwrap() {
            SettingsAction::SearchCities {
                place,
                query,
                generation,
                language,
            } => {
                assert_eq!(place, EditorPlace::Settings);
                assert_eq!(query, "Hanoi");
                assert_eq!(generation, editor.search_generation);
                assert_eq!(language, "en");
            }
            _ => panic!("expected city search action"),
        }
        assert_eq!(editor.busy, Some(SettingsBusy::Searching));
    }

    pub(crate) fn place(city: &str, country: &str, at: Option<(f64, f64)>) -> SavedCity {
        SavedCity {
            city: city.into(),
            country: country.into(),
            latitude: at.map(|at| at.0),
            longitude: at.map(|at| at.1),
            timezone: "auto".into(),
            ..SavedCity::default()
        }
    }

    pub(crate) fn test_folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("weatherwidget-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A settings.toml written before the city list existed.
    const ONE_CITY_SETTINGS: &str = r#"city = "Thành phố Hà Nội"
country = "Việt Nam"
latitude = 20.99080945001742
longitude = 105.79584330885108
timezone = "Asia/Bangkok"
temperature_unit = "fahrenheit"
refresh_minutes = 45
language = "en"
"#;

    #[test]
    fn old_settings_keep_everything_and_become_a_list() {
        let folder = test_folder("migrate");
        let path = folder.join("settings.toml");
        fs::write(&path, ONE_CITY_SETTINGS).unwrap();
        let load = Settings::load(&path);
        assert!(load.migrated && load.warning.is_none());
        let settings = load.settings;
        assert_eq!(settings.city, "Thành phố Hà Nội");
        assert_eq!(settings.language, "en");
        assert_eq!(settings.temperature_unit, "fahrenheit");
        assert_eq!(settings.refresh_minutes, 45);
        assert_eq!(settings.timezone, "Asia/Bangkok");
        assert_eq!(settings.cities, vec![settings.shown_city()]);

        // Written once, then stable.
        save_settings_file(&path, &settings).unwrap();
        let again = Settings::load(&path);
        assert!(!again.migrated);
        assert_eq!(again.settings, settings);

        // A new installation has no city and nothing to migrate.
        let fresh = Settings::load(&folder.join("new").join("settings.toml"));
        assert!(!fresh.migrated && fresh.settings.cities.is_empty());
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn chosen_city_and_list_survive_a_restart() {
        let folder = test_folder("select");
        let path = folder.join("settings.toml");
        let mut settings: Settings = toml::from_str(ONE_CITY_SETTINGS).unwrap();
        settings.normalize();
        let mut list = settings.city_list();
        let tokyo = place("Tokyo", "Japan", Some((35.6895, 139.6917)));
        assert_eq!(list.add(tokyo.clone()), Ok(1));
        assert!(list.select(&tokyo));
        settings.set_city_list(list);
        // The timezone belongs to the city, or Tokyo would run on Hanoi time.
        assert_eq!(settings.timezone, "auto");
        save_settings_file(&path, &settings).unwrap();

        let mut loaded = Settings::load(&path).settings;
        assert_eq!(loaded, settings);
        assert_eq!((loaded.city.as_str(), loaded.cities.len()), ("Tokyo", 2));
        let mut list = loaded.city_list();
        assert_eq!(list.active, 1);
        list.active = 0;
        loaded.set_city_list(list);
        assert_eq!(loaded.city, "Thành phố Hà Nội");
        assert_eq!(loaded.timezone, "Asia/Bangkok");
        assert_eq!((loaded.language, loaded.refresh_minutes), ("en".into(), 45));
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn hand_edited_city_lists_are_cleaned_up() {
        let mut settings: Settings = toml::from_str(
            r#"city = "Paris"
[[cities]]
city = " Hanoi "
country = "Vietnam"
[[cities]]
city = "Hà Nội"
[[cities]]
country = "Nowhere"
[[cities]]
city = "Oslo"
latitude = 99.0
longitude = 10.0
"#,
        )
        .unwrap();
        settings.normalize();
        let names: Vec<_> = settings.cities.iter().map(|city| &city.city[..]).collect();
        assert_eq!(names, ["Hanoi", "Oslo", "Paris"]);
        assert_eq!(settings.cities[1].latitude, None);
        assert_eq!(settings.city_list().active, 2);

        // Only a list: its first city is shown.
        let mut settings: Settings =
            toml::from_str("[[cities]]\ncity = \"Oslo\"\n[[cities]]\ncity = \"Rome\"\n").unwrap();
        settings.normalize();
        assert_eq!(settings.city, "Oslo");
    }

    #[test]
    fn the_same_place_is_added_only_once() {
        let mut list = CityList::default();
        let hanoi = place("Thành phố Hà Nội", "Việt Nam", Some((20.9908, 105.7958)));
        assert_eq!(list.add(hanoi), Ok(0));
        // Found by name, in the other language, or without coordinates.
        for (city, country, at) in [
            ("Hanoi", "Vietnam", Some((21.0245, 105.8412))),
            ("Hà Nội", "Việt Nam", Some((21.0245, 105.8412))),
            ("Hà Nội", "", None),
            ("Thanh Xuân", "Việt Nam", Some((20.9935, 105.7990))),
        ] {
            assert_eq!(list.add(place(city, country, at)), Err(0), "{city}");
        }
        // Namesakes far apart, and two unnamed places in one region.
        let mut springfields = [
            place("Springfield", "United States", Some((39.8, -89.6))),
            place("Springfield", "United States", Some((42.1, -72.6))),
        ];
        springfields[0].region = "Illinois".into();
        springfields[1].region = "Massachusetts".into();
        for city in springfields {
            assert!(list.add(city).is_ok());
        }
        for at in [(10.0, 100.0), (10.2, 100.0)] {
            assert!(list.add(place(UNNAMED_LOCATION, "", Some(at))).is_ok());
        }
        assert_eq!(
            city_labels(&list.cities, "vi")[..3],
            [
                "Thành phố Hà Nội, Việt Nam",
                "Springfield, Illinois, United States",
                "Springfield, Massachusetts, United States",
            ]
        );
        assert_eq!(city_labels(&list.cities, "en")[0], "Hanoi, Vietnam");
        assert_eq!(city_labels(&list.cities, "vi")[3], "Vị trí hiện tại");
        assert_eq!(city_labels(&list.cities, "en")[3], "Current location");
    }

    #[test]
    fn city_names_follow_the_language_in_both_directions() {
        let names = |city: &str, country: &str| weather::PlaceNames {
            city: city.into(),
            country: country.into(),
            region: String::new(),
        };
        let mut japan = place("Nhật Bản", "Nhật Bản", Some((35.68536, 139.7531)));
        // Added in English, shown in Vietnamese.
        let mut danang = place("Da Nang", "Vietnam", Some((16.0678, 108.2208)));
        let mut hanoi = place("Thành phố Hà Nội", "Việt Nam", Some((20.99, 105.8)));
        japan.set_names(weather::LocalNames {
            vi: names("Nhật Bản", "Nhật Bản"),
            en: names("Japan", "Japan"),
        });
        danang.set_names(weather::LocalNames {
            vi: names("Đà Nẵng", "Việt Nam"),
            en: names("Da Nang", "Vietnam"),
        });
        hanoi.set_names(weather::LocalNames {
            vi: names("Hà Nội", "Việt Nam"),
            en: names("Hanoi", "Vietnam"),
        });
        let cities = vec![japan.clone(), danang, hanoi];
        assert_eq!(
            city_labels(&cities, "en"),
            ["Japan", "Da Nang, Vietnam", "Hanoi, Vietnam"]
        );
        assert_eq!(
            city_labels(&cities, "vi"),
            [
                "Nhật Bản",
                "Đà Nẵng, Việt Nam",
                "Thành phố Hà Nội, Việt Nam"
            ]
        );

        // Names survive saving, also for the city being shown, and the window,
        // tray icon and popup use them.
        let mut settings = Settings {
            language: "en".into(),
            ..Settings::default()
        };
        settings.set_city_list(CityList { cities, active: 0 });
        let text = toml::to_string_pretty(&settings).unwrap();
        let mut loaded: Settings = toml::from_str(&text).unwrap();
        loaded.normalize();
        assert_eq!(loaded, settings);
        assert_eq!(loaded.shown_name(), "Japan");
        let look = tray_look(&loaded, Some(&panel_snapshot(false)), false, false);
        assert!(look.tooltip.starts_with("Japan:"), "{}", look.tooltip);
        // The stored name, and with it the cache, does not change.
        assert_eq!(loaded.city, "Nhật Bản");

        // An entry whose names are not known yet can still be selected.
        let mut list = loaded.city_list();
        list.active = 1;
        japan.names = None;
        assert!(list.select(&japan));
        assert_eq!(list.active, 0);
        // Editing the name by hand drops the names found for the old one.
        loaded.city = "Osaka".into();
        loaded.normalize();
        assert_eq!(loaded.shown_name(), "Osaka");
    }

    #[test]
    fn removing_cities_keeps_one_and_a_valid_choice() {
        let mut list = CityList::default();
        for (index, name) in ["A", "B", "C", "D"].iter().enumerate() {
            list.add(place(name, "", Some((index as f64 * 10.0, 0.0))))
                .unwrap();
        }
        let shown = |list: &CityList| list.cities[list.active].city.clone();
        list.active = 2;
        assert!(list.remove(0));
        assert_eq!(shown(&list), "C");
        assert!(list.remove(2));
        assert_eq!(shown(&list), "C");
        // The shown one: the first remaining city takes over.
        assert!(list.remove(1));
        assert_eq!(shown(&list), "B");
        assert!(!list.remove(0));
        assert_eq!(list.cities.len(), 1);
    }

    #[test]
    fn every_city_has_its_own_cache() {
        let folder = test_folder("cache");
        let old = folder.join("weather.json");
        let mut settings = Settings {
            city: "Hanoi".into(),
            country: "Vietnam".into(),
            latitude: Some(21.0245),
            longitude: Some(105.8412),
            ..Settings::default()
        };
        settings.normalize();
        let hanoi = settings.shown_city();
        let tokyo = place("Tokyo", "Japan", Some((35.6895, 139.6917)));
        let mut list = settings.city_list();
        list.add(tokyo.clone()).unwrap();
        settings.set_city_list(list);
        let weather = |city: &SavedCity, temperature: f64| WeatherSnapshot {
            requested_city: city.city.clone(),
            requested_country: city.country.clone(),
            requested_latitude: city.latitude,
            requested_longitude: city.longitude,
            current_temperature: temperature,
            ..panel_snapshot(false)
        };
        let show = |settings: &mut Settings, city: &SavedCity| {
            let mut list = settings.city_list();
            assert!(list.select(city));
            settings.set_city_list(list);
        };
        let cached = |settings: &Settings| {
            load_city_cache(&old, settings).map(|weather| weather.current_temperature)
        };

        // The single file of the old version still serves its own city only.
        save_cache(&old, &weather(&hanoi, 20.0)).unwrap();
        assert_eq!(cached(&settings), Some(20.0));
        show(&mut settings, &tokyo);
        assert_eq!(cached(&settings), None);

        // Offline, each city gets its own last weather back.
        save_cache(&city_cache_path(&old, &tokyo), &weather(&tokyo, 5.0)).unwrap();
        save_cache(&city_cache_path(&old, &hanoi), &weather(&hanoi, 21.0)).unwrap();
        save_cache(&city_cache_path(&old, &hanoi), &weather(&hanoi, 22.0)).unwrap();
        assert_eq!(cached(&settings), Some(5.0));
        show(&mut settings, &hanoi);
        assert_eq!(cached(&settings), Some(22.0));
        settings.temperature_unit = "fahrenheit".into();
        assert_eq!(cached(&settings), None);

        // No coordinates: still separate, and safe as a file name.
        let names = ["東京", "Đà Nẵng", "A/B:C"].map(|city| {
            let path = city_cache_path(&old, &place(city, "", None));
            path.file_name().unwrap().to_string_lossy().into_owned()
        });
        assert!(names.iter().all(|name| name.is_ascii()));
        assert!(names[0] != names[1] && names[1] != names[2]);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn city_menu_stays_below_the_header_and_on_screen() {
        for (work, main) in [
            ((0.0, 0.0, 2048.0, 1104.0), (604.0, 312.0)),
            ((0.0, 0.0, 2048.0, 1104.0), (1208.0, 624.0)),
            ((-1536.0, 0.0, 0.0, 816.0), (-1536.0, 0.0)),
            ((0.0, 0.0, 1024.0, 560.0), (92.0, 40.0)),
        ] {
            let size = flyout_size(work);
            for count in [1, 2, 8, 50] {
                let [x, y, width, height] =
                    city_menu_rect(work, main, size, count).map(|value| value as f64);
                assert!(y >= main.1 + 44.0);
                assert!(x >= main.0 && x + width <= main.0 + size.0);
                assert!(y + height <= main.1 + size.1);
                assert!(x >= work.0 && x + width <= work.2 && y + height <= work.3);
            }
        }
    }

    #[test]
    fn city_menu_shows_scrolls_and_picks_cities() {
        for scale in [1.0_f32, 1.25, 1.5] {
            for (count, active) in [(1, 0), (3, 1), (30, 25)] {
                let labels: Vec<String> = (0..count)
                    .map(|index| format!("Thành phố rất là dài số {index}, Việt Nam và nữa"))
                    .collect();
                let [_, _, width, height] =
                    city_menu_rect((0.0, 0.0, 2048.0, 1104.0), (604.0, 312.0), MAIN, count);
                let ctx = lato_context(scale);
                let pass = |events: Vec<egui::Event>| {
                    let mut chosen = None;
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, height),
                        )),
                        events,
                        ..Default::default()
                    };
                    let output = ctx.run(input, |ctx| {
                        chosen = chosen.or(city_menu_panel(ctx, &labels, active, 7, 1.0));
                    });
                    (chosen, output)
                };
                for _ in 0..4 {
                    pass(Vec::new());
                }
                let (_, output) = pass(Vec::new());
                let visible: Vec<(String, egui::Rect)> = panel_texts(&output)
                    .into_iter()
                    .map(|(text, rect, clip)| (text, rect.intersect(clip)))
                    .collect();
                // The shown city is in view, and nothing leaves the card.
                let find = |index: usize| {
                    visible
                        .iter()
                        .find(|(text, _)| text.contains(&format!("số {index},")))
                        .map(|(_, rect)| *rect)
                };
                let card = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height))
                    .shrink(CITY_MENU_PADDING - 0.5);
                assert!(visible.iter().all(|(_, rect)| card.contains_rect(*rect)));
                assert!(visible.len() == count.min(9) || (count > 9 && visible.len() >= 8));
                let row = find(active).unwrap_or_else(|| panic!("{scale} {count}: {visible:?}"));
                let mut chosen = None;
                for event in click_events(row.center()) {
                    chosen = chosen.or(pass(vec![event]).0);
                }
                assert_eq!(chosen, Some(active));
            }
        }
    }

    /// A drawer in which everything is seen without scrolling.
    const FORM: egui::Vec2 = egui::Vec2::new(404.0, 760.0);

    /// The form of the drawer of the classic board, driven event by event.
    pub(crate) fn settings_pass(
        ctx: &egui::Context,
        editor: &mut SettingsEditor,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        form_pass(ctx, FORM, editor, events).0
    }

    /// Whether the form was closed as well.
    fn form_pass(
        ctx: &egui::Context,
        size: egui::Vec2,
        editor: &mut SettingsEditor,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, bool) {
        let (tx, _rx) = mpsc::channel();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let input = egui::RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        };
        let mut closed = false;
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    apply_liquid_glass_visuals(ui);
                    closed |= board::drawer::form(ui, rect, editor, &tx, [false; 2]);
                });
        });
        (output, closed)
    }

    /// Visible remove buttons of the saved cities.
    fn remove_buttons(output: &egui::FullOutput) -> Vec<egui::Pos2> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    // The hovered one is a little larger.
                    if rect.corner_radius == egui::CornerRadius::same(10)
                        && (rect.rect.width() - 20.0).abs() < 2.5
                        && (rect.rect.height() - 20.0).abs() < 2.5
                        && clipped.clip_rect.contains_rect(rect.rect) =>
                {
                    Some(rect.rect.center())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn settings_removes_cities_but_not_the_last_one() {
        let ctx = lato_context(1.25);
        let mut editor = SettingsEditor {
            open: true,
            ..SettingsEditor::default()
        };
        editor.draft.language = "vi".into();
        for (name, latitude) in [("Hà Nội", 21.0), ("Huế", 16.5), ("Đà Lạt", 11.9)] {
            editor.add_city(place(name, "Việt Nam", Some((latitude, 107.0))), None);
            assert!(!editor.status_is_error);
        }
        editor.add_city(place("Hue", "Vietnam", Some((16.46, 107.0))), None);
        assert!(editor.status_is_error && editor.status.contains("Huế"));
        assert_eq!(editor.draft.list.cities.len(), 3);

        let click_remove = |editor: &mut SettingsEditor, index: usize| {
            for _ in 0..3 {
                settings_pass(&ctx, editor, Vec::new());
            }
            let buttons = remove_buttons(&settings_pass(&ctx, editor, Vec::new()));
            assert_eq!(buttons.len(), editor.draft.list.cities.len());
            for event in click_events(buttons[index]) {
                settings_pass(&ctx, editor, vec![event]);
            }
        };
        click_remove(&mut editor, 0);
        let names = |editor: &SettingsEditor| -> Vec<String> {
            let cities = &editor.draft.list.cities;
            cities.iter().map(|city| city.city.clone()).collect()
        };
        assert_eq!(names(&editor), ["Huế", "Đà Lạt"]);
        assert_eq!(editor.draft.list.active, 0);
        click_remove(&mut editor, 1);
        assert_eq!(names(&editor), ["Huế"]);
        click_remove(&mut editor, 0);
        assert_eq!(names(&editor), ["Huế"]);
    }

    #[test]
    fn clicking_a_search_result_adds_the_city_to_the_draft() {
        let ctx = lato_context(1.25);
        let mut editor = SettingsEditor {
            open: true,
            ..SettingsEditor::default()
        };
        editor.draft.language = "vi".into();
        editor.add_city(place("Hà Nội", "Việt Nam", Some((21.02, 105.84))), None);
        // Picking the same result twice adds it once.
        for expected_error in [false, true] {
            editor.search_query = "Osaka".into();
            editor.results = vec![weather::CityResult {
                id: None,
                name: "Osaka".into(),
                region: None,
                country: Some("Nhật Bản".into()),
                latitude: 34.69,
                longitude: 135.5,
                timezone: Some("Asia/Tokyo".into()),
            }];
            let mut output = settings_pass(&ctx, &mut editor, Vec::new());
            for _ in 0..3 {
                output = settings_pass(&ctx, &mut editor, Vec::new());
            }
            let result = panel_texts(&output)
                .into_iter()
                .find(|(text, ..)| text == "Osaka, Nhật Bản")
                .expect("the search result");
            for event in click_events(result.1.center()) {
                settings_pass(&ctx, &mut editor, vec![event]);
            }
            assert_eq!(editor.draft.list.cities.len(), 2);
            assert_eq!(editor.draft.list.active, 0);
            assert_eq!(editor.status_is_error, expected_error);
            assert!(editor.results.is_empty() && editor.search_query.is_empty());
        }
    }

    #[test]
    fn start_with_windows_is_ticked_in_settings() {
        for (scale, language, label) in [
            (1.0_f32, "en", "Start with Windows"),
            (1.25, "vi", "Khởi động cùng Windows"),
            (1.5, "vi", "Khởi động cùng Windows"),
        ] {
            let ctx = lato_context(scale);
            let mut editor = SettingsEditor {
                open: true,
                ..SettingsEditor::default()
            };
            editor.draft.language = language.into();
            let mut output = settings_pass(&ctx, &mut editor, Vec::new());
            for _ in 0..3 {
                output = settings_pass(&ctx, &mut editor, Vec::new());
            }
            let (_, text, _) = panel_texts(&output)
                .into_iter()
                .find(|(text, ..)| text == label)
                .expect("the checkbox label");
            // The box and its label together are centred like the buttons.
            let center = (text.left() - 26.0 + text.right()) / 2.0;
            assert!((center - FORM.x / 2.0).abs() < 3.0, "{center}");
            // On the box, then on the label.
            let on_box = egui::pos2(text.left() - 17.0, text.center().y);
            for (point, expected) in [(on_box, true), (text.center(), false)] {
                for event in click_events(point) {
                    settings_pass(&ctx, &mut editor, vec![event]);
                }
                assert_eq!(editor.draft.start_with_windows, expected);
            }
        }
    }

    #[test]
    fn long_city_list_scrolls_inside_settings() {
        for scale in [1.0_f32, 1.25, 1.5] {
            let ctx = lato_context(scale);
            let mut editor = SettingsEditor {
                open: true,
                ..SettingsEditor::default()
            };
            editor.draft.language = "vi".into();
            for index in 0..40 {
                let name = format!("Thành phố số {index}");
                let at = Some((index as f64, 0.0));
                editor.add_city(place(&name, "Việt Nam", at), None);
            }
            let mut output = settings_pass(&ctx, &mut editor, Vec::new());
            for _ in 0..60 {
                output = settings_pass(&ctx, &mut editor, Vec::new());
            }
            let rows: Vec<_> = panel_texts(&output)
                .into_iter()
                .filter(|(text, ..)| text.contains(" số ") && !text.starts_with("Đã"))
                .collect();
            assert!(rows.len() >= 4, "{}", rows.len());
            // The city just added is in view.
            assert!(rows.iter().any(|(text, ..)| text.contains("số 39")));
            // Save and the close button do not scroll with it.
            let save = settings_pills(&output.shapes).pop().unwrap();
            assert!((save.bottom() - (FORM.y - 13.0)).abs() < 1.1, "{save:?}");
            assert!(rows.iter().all(|(_, _, clip)| clip.bottom() < save.top()));
            assert_eq!(round_circles(&output.shapes).len(), 1);
        }
    }

    #[test]
    fn settings_save_round_trips_location_and_preserves_other_options() {
        let path = env::temp_dir().join(format!(
            "weatherwidget-settings-test-{}.toml",
            std::process::id()
        ));
        let settings = Settings {
            city: "Ho Chi Minh City".into(),
            country: "Vietnam".into(),
            latitude: Some(10.8231),
            longitude: Some(106.6297),
            timezone: "Asia/Ho_Chi_Minh".into(),
            temperature_unit: "fahrenheit".into(),
            refresh_minutes: 45,
            language: "en".into(),
            theme: "system".into(),
            board_style: "classic".into(),
            cities: Vec::new(),
        };
        save_settings_file(&path, &settings).unwrap();
        let loaded: Settings = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let _ = fs::remove_file(path);
        assert_eq!(loaded.city, "Ho Chi Minh City");
        assert_eq!(loaded.country, "Vietnam");
        assert_eq!(loaded.latitude, Some(10.8231));
        assert_eq!(loaded.longitude, Some(106.6297));
        assert_eq!(loaded.timezone, "Asia/Ho_Chi_Minh");
        assert_eq!(loaded.temperature_unit, "fahrenheit");
        assert_eq!(loaded.refresh_minutes, 45);
        assert_eq!(loaded.language, "en");
        assert_eq!(loaded.theme, "system");
        assert_eq!(loaded.board_style, "classic");
    }

    #[test]
    fn old_location_cache_does_not_match_a_new_city() {
        let settings = Settings {
            city: "Hanoi".into(),
            ..Settings::default()
        };
        let snapshot = WeatherSnapshot {
            city: "Bangkok".into(),
            requested_city: String::new(),
            requested_country: String::new(),
            requested_latitude: None,
            requested_longitude: None,
            timezone: "Asia/Bangkok".into(),
            temperature_unit: "celsius".into(),
            updated_at: chrono::Utc::now(),
            current_temperature: 30.0,
            condition: "Sunny".into(),
            humidity: None,
            wind_speed: None,
            weather_code: Some(0),
            apparent_temperature: Some(32.0),
            uv_index: Some(5.0),
            is_day: Some(true),
            wind_direction: None,
            utc_offset_seconds: None,
            hourly: Vec::new(),
            daily: Vec::new(),
        };
        assert!(!settings.matches_snapshot(&snapshot));
    }

    #[test]
    fn invalid_unit_falls_back_to_celsius() {
        let mut settings = Settings {
            temperature_unit: "kelvin".into(),
            ..Settings::default()
        };
        settings.normalize();
        assert_eq!(settings.temperature_unit, "celsius");
    }

    #[test]
    fn weather_window_opens_in_the_middle_of_the_work_area() {
        assert_eq!(
            centered_position((0.0, 0.0, 2048.0, 1104.0), (460.0, 780.0)),
            (794.0, 162.0)
        );
        // A second monitor to the left, taskbar excluded.
        assert_eq!(
            centered_position((-1920.0, 40.0, 0.0, 1080.0), (400.0, 600.0)),
            (-1160.0, 260.0)
        );
        // Never above/left of a work area that is too small.
        assert_eq!(
            centered_position((100.0, 50.0, 400.0, 300.0), (460.0, 780.0)),
            (100.0, 50.0)
        );
    }

    #[test]
    fn tray_popups_open_beside_the_icon_and_stay_on_screen() {
        let work = (0.0, 0.0, 2560.0, 1380.0);
        let icon = (2200.0, 1390.0, 2230.0, 1430.0);
        // Bottom taskbar: above the work area edge, centred on the icon.
        assert_eq!(
            tray_popup_position(icon, work, (400.0, 200.0), 10.0),
            (2015.0, 1170.0)
        );
        // Close to the right edge it moves left instead of being cut off.
        let (x, _) =
            tray_popup_position((2530.0, 1390.0, 2560.0, 1430.0), work, (400.0, 200.0), 10.0);
        assert_eq!(x, 2150.0);
        // Inside the overflow panel: above the icon itself.
        let (_, y) =
            tray_popup_position((2100.0, 1200.0, 2130.0, 1230.0), work, (400.0, 200.0), 10.0);
        assert_eq!(y, 990.0);
        // Top taskbar: below it.
        let (_, y) = tray_popup_position(
            (2200.0, 5.0, 2230.0, 45.0),
            (0.0, 50.0, 2560.0, 1440.0),
            (400.0, 200.0),
            10.0,
        );
        assert_eq!(y, 60.0);
    }

    #[test]
    fn icon_in_the_hidden_panel_is_located_by_the_pointer() {
        let chevron = (2213.0, 1380.0, 2253.0, 1440.0);
        assert_eq!(icon_rect_near(Some(chevron), (2230, 1400)), chevron);
        assert_eq!(
            icon_rect_near(Some(chevron), (2150, 1300)),
            (2134.0, 1284.0, 2166.0, 1316.0)
        );
        assert_eq!(icon_rect_near(None, (100, 50)), (84.0, 34.0, 116.0, 66.0));
    }

    #[test]
    fn tray_icon_text_covers_values_and_states() {
        assert_eq!(tray_icon_text(Some(15.6), false, true), "16°");
        assert_eq!(tray_icon_text(Some(-0.4), false, true), "0°");
        assert_eq!(tray_icon_text(Some(-5.0), false, true), "-5°");
        assert_eq!(tray_icon_text(Some(-12.0), false, true), "-12");
        assert_eq!(tray_icon_text(Some(101.7), false, true), "102");
        // Cached weather stays visible after a failed refresh.
        assert_eq!(tray_icon_text(Some(16.0), true, true), "16°");
        assert_eq!(tray_icon_text(None, false, true), "...");
        assert_eq!(tray_icon_text(None, true, true), "!");
        assert_eq!(tray_icon_text(None, false, false), "?");
        assert_eq!(tray_icon_text(Some(f64::NAN), true, true), "!");
    }

    #[test]
    fn tray_icon_is_drawn_large_and_inside_its_pixels() {
        for size in [16usize, 20, 24, 32, 40] {
            for text in ["16°", "8°", "-5°", "-12", "102", "28°", "...", "!", "?"] {
                let mask = tray_text_mask(text, size);
                assert_eq!(mask.len(), size * size);
                let rows: Vec<usize> = (0..size)
                    .filter(|y| (0..size).any(|x| mask[y * size + x] > 100))
                    .collect();
                assert!(!rows.is_empty(), "{text} at {size} is empty");
                if text.chars().any(|ch| ch.is_ascii_digit()) {
                    let height = rows[rows.len() - 1] - rows[0] + 1;
                    assert!(
                        height * 100 >= size * 40,
                        "{text} at {size} is only {height} px tall"
                    );
                    // Nothing solid on the outermost rows: not cut off.
                    assert!(rows[0] > 0 && rows[rows.len() - 1] + 1 < size);
                }
            }
        }
        assert_ne!(tray_text_mask("16°", 20), tray_text_mask("17°", 20));
    }

    #[test]
    fn hover_popup_opens_after_a_rest_and_closes_on_leave_or_click() {
        let mut hover = HoverState::default();
        assert!(hover.step(true, 1_000));
        assert!(!hover.open, "passing over must not open it");
        hover.step(true, 1_000 + TRAY_HOVER_OPEN_MS);
        assert!(hover.open);
        // A single stray sample outside does not close it.
        assert!(hover.step(false, 2_000));
        assert!(hover.open);
        hover.step(true, 2_050);
        assert!(hover.step(false, 2_100));
        assert!(!hover.step(false, 2_100 + TRAY_HOVER_CLOSE_MS));
        assert!(!hover.open);
        // A click closes it until the pointer has left the icon.
        hover.step(true, 3_000);
        hover.step(true, 3_300);
        hover.click();
        hover.step(true, 9_000);
        assert!(!hover.open);
        hover.step(false, 9_100);
        hover.step(false, 9_300);
        hover.step(true, 9_400);
        hover.step(true, 9_700);
        assert!(hover.open);
    }

    #[test]
    fn hover_popup_and_menu_stay_and_close_together() {
        // Right click while the popup shows keeps both, wherever the pointer
        // goes afterwards.
        let mut state = PopupWithMenu::default();
        assert!(state.popup_open(true));
        assert!(state.right_click(true));
        assert!(state.popup_open(true));
        state.sync(false, true);
        assert!(state.popup_open(false));
        // Esc, a click outside or a menu item closes both, also with the
        // pointer still on the icon, until it has left once.
        state.sync(true, false);
        assert!(!state.popup_open(true));
        state.sync(true, false);
        assert!(!state.popup_open(true));
        state.sync(false, false);
        assert!(state.popup_open(true));

        // A second right click closes only the menu while on the icon.
        assert!(state.right_click(true));
        assert!(!state.right_click(true));
        state.sync(true, false);
        assert!(state.popup_open(true));
        assert!(!state.popup_open(false));

        // No popup when the menu opened: none appears later under it.
        let mut state = PopupWithMenu::default();
        assert!(state.right_click(false));
        assert!(!state.popup_open(true));
    }

    /// All states of the update area, with the longest texts.
    fn update_states() -> Vec<Updater> {
        let mut states: Vec<_> = update::tests::updaters_in_every_phase();
        for error in update::tests::every_error() {
            let mut updater = Updater::default();
            updater.restart_failed(error);
            states.push(updater);
        }
        states
    }

    #[test]
    fn about_shows_every_update_state_in_full() {
        for scale in [1.0_f32, 1.25, 1.5] {
            for language in ["vi", "en"] {
                for updater in update_states() {
                    let ctx = lato_context(scale);
                    let size = egui::vec2(ABOUT_WIDTH, ABOUT_HEIGHT);
                    let pass = |events| {
                        let input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            events,
                            ..Default::default()
                        };
                        let mut result = (false, None);
                        let output = ctx.run(input, |ctx| {
                            result = about_panel(ctx, language, &updater, 1.0);
                        });
                        (output, result)
                    };
                    pass(Vec::new());
                    let (output, _) = pass(Vec::new());
                    let card = egui::Rect::from_min_size(egui::Pos2::ZERO, size)
                        .shrink(ABOUT_INSET + 12.0);
                    let texts = panel_texts(&output);
                    let status = updater.status(language);
                    assert!(
                        status.is_empty() || texts.iter().any(|(text, ..)| *text == status),
                        "{status}"
                    );
                    let version = env!("CARGO_PKG_VERSION");
                    assert!(texts.iter().any(|(text, ..)| text.ends_with(version)));
                    for (index, (text, rect, _)) in texts.iter().enumerate() {
                        assert!(card.contains_rect(*rect), "{language}: '{text}' {rect:?}");
                        for (other, other_rect, _) in &texts[index + 1..] {
                            let overlap = rect.intersect(*other_rect);
                            assert!(
                                !(overlap.width() > 1.0 && overlap.height() > 1.0),
                                "'{text}' over '{other}'"
                            );
                        }
                    }
                    // `layout_job` shortens a status that needs a third line.
                    for clipped in &output.shapes {
                        if let egui::Shape::Text(text) = &clipped.shape {
                            assert!(!text.galley.elided, "'{}'", text.galley.text());
                        }
                    }
                    let pills = settings_pills(&output.shapes);
                    assert_eq!(pills.len(), updater.actions().len());
                    for (pill, action) in pills.iter().zip(updater.actions()) {
                        assert!(card.contains_rect(*pill), "{pill:?}");
                        let label = action.label(language);
                        let (_, text, _) = texts.iter().find(|(text, ..)| text == label).unwrap();
                        assert!(pill.shrink2(egui::vec2(6.0, 0.0)).contains_rect(*text));
                        let mut clicked = None;
                        for event in click_events(pill.center()) {
                            let (_, (close, action)) = pass(vec![event]);
                            assert!(!close);
                            clicked = clicked.or(action);
                        }
                        assert_eq!(clicked, Some(*action));
                    }
                }
            }
        }
    }

    #[test]
    fn update_banner_fits_the_footer_and_does_not_drag_the_window() {
        let snapshot = panel_snapshot(false);
        let version = update::Version::parse("10.20.30").unwrap();
        for language in ["vi", "en"] {
            for ready in [false, true] {
                let settings = Settings {
                    city: "Hanoi".into(),
                    language: language.into(),
                    ..Settings::default()
                };
                let panel = WeatherPanel {
                    settings: &settings,
                    snapshot: Some(&snapshot),
                    location: "Hà Nội".into(),
                    footer: "Cập nhật lúc nãy".into(),
                    failed: false,
                    cities_open: false,
                    maximized: false,
                    radius: board_radius(false),
                    motion: false,
                    update: Some((version, ready)),
                    now: snapshot.updated_at,
                };
                let size = egui::vec2(840.0, 480.0);
                let ctx = lato_context(1.25);
                run_panel(&ctx, size, &panel, Vec::new());
                let output = run_panel(&ctx, size, &panel, Vec::new());
                let footer = panel_layout(egui::Rect::from_min_size(egui::Pos2::ZERO, size)).footer;
                let texts: Vec<_> = panel_texts(&output)
                    .into_iter()
                    .filter(|(_, rect, _)| footer.contains(rect.center()))
                    .collect();
                assert!(texts[0].0.contains("10.20.30"), "{texts:?}");
                let wanted: &[UpdateAction] = if ready {
                    &[UpdateAction::Restart, UpdateAction::Later]
                } else {
                    &[
                        UpdateAction::Install,
                        UpdateAction::Later,
                        UpdateAction::ViewRelease,
                    ]
                };
                assert_eq!(texts.len(), wanted.len() + 1);
                for pair in texts.windows(2) {
                    assert!(pair[0].1.right() + 4.0 < pair[1].1.left(), "{pair:?}");
                }
                for (action, (label, rect, _)) in wanted.iter().zip(&texts[1..]) {
                    assert_eq!(label, action.label(language));
                    assert!(footer.contains_rect(*rect));
                    let mut seen = PanelActions::default();
                    for event in click_events(rect.center()) {
                        let input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            events: vec![event],
                            ..Default::default()
                        };
                        let _ = ctx.run(input, |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(
                                ctx,
                                |ui| {
                                    apply_liquid_glass_visuals(ui);
                                    let actions =
                                        weather_panel(ui, &panel, 1.0, &Default::default());
                                    seen.drag |= actions.drag;
                                    seen.update = seen.update.or(actions.update);
                                },
                            );
                        });
                    }
                    assert_eq!((seen.update, seen.drag), (Some(*action), false));
                }
            }
        }
    }

    #[test]
    fn a_closed_menu_does_not_come_back_as_an_empty_window() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let (menu, about) = (context_menu_viewport_id(), about_viewport_id());
        let root_frame = |with_menu: bool| {
            ctx.run(egui::RawInput::default(), |ctx| {
                repaint_changed_glass(ctx);
                for id in [Some(about), with_menu.then_some(menu)]
                    .into_iter()
                    .flatten()
                {
                    ctx.show_viewport_deferred(id, egui::ViewportBuilder::default(), |_, _| {});
                }
            })
        };
        // Whether the windows after a frame of About include the menu.
        let menu_after_about_frame = || {
            let mut input = egui::RawInput {
                viewport_id: about,
                ..Default::default()
            };
            input.viewports.insert(about, Default::default());
            ctx.run(input, |_| {}).viewport_output.contains_key(&menu)
        };
        root_frame(true);
        root_frame(false);
        assert!(!menu_after_about_frame());
        note_glass_change(&ctx, GlassSurface::ContextMenu);
        assert!(!menu_after_about_frame());
        assert!(!root_frame(false).viewport_output.contains_key(&menu));
        assert!(!menu_after_about_frame());
        // What used to happen.
        ctx.request_repaint_of(menu);
        assert!(menu_after_about_frame());
    }

    #[test]
    fn tray_press_is_a_click_a_long_press_or_nothing() {
        const DOUBLE: u64 = 500;
        // Short click: the shell's click counts.
        let mut press = PressState::default();
        press.down(1_000, DOUBLE);
        assert!(!press.step(true, 1_400) && !press.up(true, 1_450));
        assert!(press.click(1_460));

        // Long press: fires once, and the click after the release does not
        // count, however late the release is.
        press.down(5_000, DOUBLE);
        assert!(!press.step(true, 5_000 + TRAY_HOLD_MS - 1));
        assert!(press.step(true, 5_000 + TRAY_HOLD_MS));
        assert!(!press.step(true, 6_000) && !press.up(true, 9_000));
        assert!(!press.click(9_010) && !press.click(9_020));
        // The next click right after it is a normal one.
        press.down(9_200, DOUBLE);
        assert!(!press.up(true, 9_250));
        assert!(press.click(9_260));

        // Released between two polls: still exactly one action.
        press.down(20_000, DOUBLE);
        assert!(press.up(true, 20_510));
        assert!(!press.click(20_520));

        // Dragged off the icon: nothing, also after coming back.
        press.down(30_000, DOUBLE);
        assert!(!press.step(false, 30_100) && !press.step(true, 31_000));
        assert!(!press.up(true, 31_100) && !press.click(31_110));

        // Double-click: only the first click counts, also a slow one.
        press.down(40_000, DOUBLE);
        press.up(true, 40_050);
        assert!(press.click(40_060));
        press.down(40_450, DOUBLE);
        press.up(true, 40_500);
        assert!(!press.click(40_510));
        // Two separate clicks both count.
        press.down(42_000, DOUBLE);
        press.up(true, 42_050);
        assert!(press.click(42_060));

        // Clicks without a recent press: touch, or no mouse hook.
        assert!(PressState::default().click(1));
        press.down(50_000, DOUBLE);
        press.step(true, 50_600);
        press.up(true, 50_700);
        assert!(press.click(50_700 + TRAY_RELEASE_GRACE_MS));
    }

    #[test]
    fn long_press_popup_stays_until_it_is_closed() {
        let mut state = PopupWithMenu::default();
        state.hold();
        state.sync(false, false);
        assert!(state.popup_open(false), "stays without the pointer");
        // Closed with the pointer still on the icon: it does not come back
        // until the pointer has left once.
        assert!(state.release());
        assert!(!state.popup_open(true));
        assert!(!state.release());
        state.sync(false, false);
        assert!(state.popup_open(true) && !state.popup_open(false));

        // Right click opens the menu beside it; both close together.
        state.hold();
        assert!(state.right_click(false));
        state.sync(false, true);
        assert!(state.popup_open(false));
        state.sync(false, false);
        assert!(!state.popup_open(false));

        // Long press with the menu open: only the popup is left.
        assert!(state.right_click(true));
        state.hold();
        state.sync(false, false);
        assert!(state.popup_open(false) && !state.menu_open);
    }

    #[test]
    fn menu_opens_beside_the_hover_popup() {
        let work = (0.0, 0.0, 2048.0, 1104.0);
        let size = (208.0, 200.0);
        let popup = (1532.0, 924.0, 444.0, 172.0);
        // Left side, bottom edges aligned.
        let place = menu_beside_popup(work, popup, None, size);
        assert_eq!(place, Some((1314.0, 896.0)));
        // The centred main window is higher up and changes nothing.
        let main = (604.0, 312.0, 840.0, 480.0);
        assert_eq!(menu_beside_popup(work, popup, Some(main), size), place);
        // No room on the left: right side.
        let left_popup = (100.0, 924.0, 444.0, 172.0);
        assert_eq!(
            menu_beside_popup(work, left_popup, None, size),
            Some((554.0, 896.0))
        );
        // No room on either side: above the popup.
        let narrow = (0.0, 0.0, 600.0, 1104.0);
        assert_eq!(
            menu_beside_popup(narrow, left_popup, None, size),
            Some((336.0, 714.0))
        );
        // 1920x1080 at 125%: left of the popup would cover the main window.
        let work = (0.0, 0.0, 1536.0, 816.0);
        let popup = (1084.0, 636.0, 444.0, 172.0);
        let main = (348.0, 168.0, 840.0, 480.0);
        let (x, y) = menu_beside_popup(work, popup, Some(main), size).unwrap();
        assert_eq!((x, y), (1200.0, 426.0));
        for other in [popup, main] {
            assert!(!cards_overlap((x, y, size.0, size.1), other));
        }
    }

    fn test_hours(count: i64) -> Vec<weather::HourlyForecast> {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 12, 25)
            .unwrap()
            .and_hms_opt(20, 0, 0)
            .unwrap();
        (0..count)
            .map(|index| weather::HourlyForecast {
                time: start + chrono::Duration::hours(index),
                temperature: 20.0 - index as f64,
                precipitation_probability: None,
                humidity: None,
                wind_speed: None,
                weather_code: None,
                apparent_temperature: None,
                uv_index: None,
                is_day: None,
            })
            .collect()
    }

    #[test]
    fn hourly_popup_starts_at_the_current_hour() {
        use chrono::TimeZone;
        let hours = test_hours(24);
        let updated = chrono::Utc
            .with_ymd_and_hms(2026, 12, 25, 13, 50, 0)
            .unwrap();
        let at = |minutes| {
            upcoming_hours(
                &hours,
                updated,
                updated + chrono::Duration::minutes(minutes),
                HOURLY_POPUP_COLUMNS,
            )
        };
        let labels = |list: Vec<(chrono::NaiveDateTime, f64)>| {
            (
                list.len(),
                list.first()
                    .map(|(time, _)| time.format("%H:%M").to_string()),
            )
        };
        assert_eq!(labels(at(0)), (10, Some("20:00".into())));
        assert_eq!(labels(at(9)), (10, Some("20:00".into())));
        // 14:00 UTC: the next local hour started.
        assert_eq!(labels(at(10)), (10, Some("21:00".into())));
        // Old cache: only what is left, then nothing.
        assert_eq!(labels(at(20 * 60)), (4, Some("16:00".into())));
        assert_eq!(labels(at(48 * 60)), (0, None));
        // A clock set back must not panic or skip hours.
        assert_eq!(labels(at(-600)), (10, Some("20:00".into())));
    }

    #[test]
    fn hourly_columns_follow_the_temperature() {
        // Each stop is hit exactly, and beyond the ends the colour stays put.
        for (celsius, [r, g, b]) in TEMPERATURE_COLORS {
            assert_eq!(
                temperature_color(celsius, false),
                egui::Color32::from_rgb(r, g, b)
            );
        }
        assert_eq!(
            temperature_color(-15.0, false),
            temperature_color(0.0, false)
        );
        assert_eq!(
            temperature_color(45.0, false),
            temperature_color(38.0, false)
        );

        // Cold is blue, cool green, warm yellow, hot orange, very hot red.
        let rgb = |celsius: f64| {
            let color = temperature_color(celsius, false);
            [color.r() as i32, color.g() as i32, color.b() as i32]
        };
        let [r, g, b] = rgb(5.0);
        assert!(b > g && g > r);
        let [r, g, b] = rgb(18.0);
        assert!(g > b && b > r);
        let [r, g, b] = rgb(24.0);
        assert!(r > 200 && g > 180 && b < 80);
        let [r, g, _] = rgb(30.0);
        assert!(r > 200 && (100..180).contains(&g));
        let [r, g, b] = rgb(38.0);
        assert!(r > 200 && g < 80 && b < 80);

        // Every degree differs, but only by a small step.
        for celsius in 0..38 {
            let (now, next) = (rgb(celsius as f64), rgb(celsius as f64 + 1.0));
            let step: i32 = (0..3).map(|i| (now[i] - next[i]).abs()).sum();
            assert!((8..=90).contains(&step), "{celsius}: {now:?} to {next:?}");
            // From teal upwards red gains on green all the way.
            if celsius >= 18 {
                assert!(next[0] - next[1] > now[0] - now[1], "{celsius}");
            }
        }

        // Same weather, same colour in Fahrenheit.
        for (celsius, fahrenheit) in [(0.0, 32.0), (15.0, 59.0), (25.0, 77.0), (35.0, 95.0)] {
            assert_eq!(
                temperature_color(fahrenheit, true),
                temperature_color(celsius, false)
            );
        }

        let shares = column_shares(&[22.0, 20.0, 18.0, 16.0, 14.0]);
        assert!(shares.windows(2).all(|pair| pair[0] > pair[1]));
        assert_eq!(shares[0], 1.0);
        assert!(shares[4] >= 0.3);
        // One degree of change stays a small step.
        let flat = column_shares(&[16.0, 15.0]);
        assert!(flat[0] - flat[1] < 0.1);
        assert!(column_shares(&[]).is_empty());
    }

    #[test]
    fn settings_form_fits_in_every_state() {
        let long_error = "City search failed: error sending request for url ".repeat(4);
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            for (language, width) in [("vi", 356.0), ("en", 356.0), ("vi", 500.0)] {
                for (results, status, busy) in [
                    (0, "", None),
                    (0, "Tìm thấy 1 vị trí phù hợp.", None),
                    (0, "Đang tìm...", Some(SettingsBusy::Searching)),
                    (1, "Tìm thấy 1 vị trí phù hợp.", None),
                    (10, "Tìm thấy 10 vị trí phù hợp.", None),
                    (0, long_error.as_str(), None),
                ] {
                    let ctx = lato_context(scale);
                    let mut editor = SettingsEditor {
                        open: true,
                        status: status.into(),
                        busy,
                        search_query: "Thành phố Hồ Chí Minh, Việt Nam".into(),
                        results: vec![springfield(); results],
                        ..SettingsEditor::default()
                    };
                    editor.draft.language = language.into();
                    // High enough for all of the results.
                    let size = egui::vec2(width, 1000.0);
                    for _ in 0..3 {
                        form_pass(&ctx, size, &mut editor, Vec::new());
                    }
                    let shapes = form_pass(&ctx, size, &mut editor, Vec::new()).0.shapes;
                    let inner = egui::Rect::from_min_size(egui::Pos2::ZERO, size)
                        .shrink2([12.0, 5.0].into());
                    for clipped in &shapes {
                        if let egui::Shape::Text(text) = &clipped.shape {
                            let visible = text.visual_bounding_rect().intersect(clipped.clip_rect);
                            assert!(
                                text.galley.text().is_empty()
                                    || !visible.is_positive()
                                    || inner.contains_rect(visible),
                                "{:?} outside at {visible:?}",
                                text.galley.text()
                            );
                        }
                    }
                    let pills = settings_pills(&shapes);
                    assert_eq!(pills.len(), 13);
                    let closes = round_circles(&shapes);
                    assert_eq!(closes.len(), 1);
                    for button in pills.iter().chain(&closes) {
                        assert!(inner.contains_rect(*button), "{button:?}");
                    }
                }
            }
        }
    }

    fn springfield() -> weather::CityResult {
        weather::CityResult {
            id: None,
            name: "Springfield".into(),
            region: Some("Massachusetts".into()),
            country: Some("United States".into()),
            latitude: 42.0,
            longitude: -72.0,
            timezone: None,
        }
    }

    /// Painted rectangles of the pill buttons and the search field.
    fn settings_pills(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Rect> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.corner_radius == egui::CornerRadius::same(GLASS_BUTTON_RADIUS)
                        && (rect.rect.height() - GLASS_BUTTON_HEIGHT).abs() < 1.5 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn settings_rows_are_balanced_and_do_not_jump() {
        for scale in [1.0_f32, 1.25, 1.5] {
            for language in ["vi", "en"] {
                let layout = |results: usize, status: &str, busy| {
                    let ctx = lato_context(scale);
                    let mut editor = SettingsEditor {
                        open: true,
                        status: status.into(),
                        busy,
                        results: vec![springfield(); results],
                        ..SettingsEditor::default()
                    };
                    editor.draft.language = language.into();
                    for _ in 0..3 {
                        settings_pass(&ctx, &mut editor, Vec::new());
                    }
                    settings_pills(&settings_pass(&ctx, &mut editor, Vec::new()).shapes)
                };
                let pills = layout(0, "", None);
                // Vietnamese, English, °C, °F, Light, Dark, System, Circle,
                // Classic, search field, Search, location, Save.
                assert_eq!(pills.len(), 13, "{pills:?}");
                let near = |a: f32, b: f32| (a - b).abs() <= 1.01;
                let (left, right) = (14.0, FORM.x - 14.0);
                assert!(pills[..4]
                    .iter()
                    .all(|pill| near(pill.top(), pills[0].top())));
                assert!(near(pills[0].width(), pills[1].width()));
                assert!(near(pills[2].width(), pills[3].width()));
                assert!(near(pills[0].left(), left) && near(pills[3].right(), right));
                assert!(pills[4..7]
                    .iter()
                    .all(|pill| near(pill.top(), pills[4].top())));
                assert!(near(pills[4].width(), pills[5].width()));
                assert!(near(pills[5].width(), pills[6].width()));
                assert!(near(pills[4].left(), left) && near(pills[6].right(), right));
                assert!(near(pills[7].top(), pills[8].top()));
                assert!(near(pills[7].width(), pills[8].width()));
                assert!(near(pills[7].left(), left) && near(pills[8].right(), right));
                assert!(near(pills[9].left(), left) && near(pills[10].right(), right));
                assert!(near(pills[9].top(), pills[10].top()));
                assert!(near(pills[9].bottom(), pills[10].bottom()));
                for pill in &pills[11..] {
                    assert!(near(pill.center().x, FORM.x / 2.0));
                }
                let gap = |above: egui::Rect, below: egui::Rect| below.top() - above.bottom();
                // Between them the caption and the one line of an empty list.
                let list = 18.0 + SETTINGS_CAPTION_GAP + GLASS_BUTTON_HEIGHT;
                assert!(near(gap(pills[9], pills[11]), list + 24.0));
                // Start with Windows is between them, with room below it.
                assert!(gap(pills[11], pills[12]) > SETTINGS_CHECK_HEIGHT + 24.0);
                // Save is at the lower edge, whatever is above it.
                assert!(near(FORM.y - pills[12].bottom(), 13.0));

                // Messages and progress move no button at all.
                for (status, busy) in [
                    ("Đã lưu vị trí.", None),
                    ("", Some(SettingsBusy::Locating)),
                    ("Đang tìm...", Some(SettingsBusy::Searching)),
                ] {
                    assert_eq!(layout(0, status, busy), pills, "{status}");
                }
                // Results only push down what is below them.
                let with_results = layout(4, "Tìm thấy 4 vị trí phù hợp.", None);
                assert_eq!(with_results[..11], pills[..11]);
                assert!(with_results[11].top() > pills[11].top() + 50.0);
                assert_eq!(with_results[12], pills[12]);
            }
        }
    }

    #[test]
    fn settings_progress_leaves_time_for_the_main_window() {
        let ctx = lato_context(1.25);
        let mut editor = SettingsEditor {
            open: true,
            busy: Some(SettingsBusy::Searching),
            ..SettingsEditor::default()
        };
        let mut delay = Duration::ZERO;
        for _ in 0..5 {
            let output = settings_pass(&ctx, &mut editor, Vec::new());
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        // Animated, but not back to back.
        assert!(delay >= Duration::from_millis(30), "{delay:?}");
        assert!(delay <= Duration::from_millis(200), "{delay:?}");
    }

    const MAIN: (f64, f64) = (840.0, 480.0);

    #[test]
    fn menu_opens_beside_the_main_window() {
        let work = (0.0, 0.0, 2048.0, 1104.0);
        let main = (604.0, 312.0, 840.0, 480.0);
        let size = (208.0, 200.0);
        // Right side, bottom edges aligned.
        assert_eq!(menu_beside_main(work, main, size), Some((1456.0, 592.0)));
        // No room on the right: left side.
        let shifted = (1100.0, 312.0, 840.0, 480.0);
        assert_eq!(menu_beside_main(work, shifted, size), Some((880.0, 592.0)));
        // Room only on the left, e.g. a monitor area cut on the right.
        assert_eq!(
            beside_main(
                (0.0, 0.0, 1500.0, 1000.0),
                (640.0, 0.0, 840.0, 480.0),
                404.0
            )
            .collect::<Vec<_>>(),
            [224.0]
        );
        // Never over the main window; the caller falls back to the tray.
        let narrow = (0.0, 0.0, 1200.0, 700.0);
        assert_eq!(
            menu_beside_main(narrow, (180.0, 110.0, 840.0, 480.0), size),
            None
        );
        // Kept above the taskbar.
        let (_, y) = menu_beside_main(work, (604.0, 700.0, 840.0, 480.0), size).unwrap();
        assert_eq!(y + size.1, 1096.0);
        for x in beside_main(work, main, size.0) {
            assert!(!cards_overlap((x, 592.0, size.0, size.1), main));
        }
    }

    #[test]
    fn light_theme_dword_is_read_as_bool() {
        assert!(!light_theme_from_dword(0));
        assert!(light_theme_from_dword(1));
    }
    #[test]
    fn tray_menu_has_its_items_in_order_and_fits_its_window() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            for (language, update, expected) in [
                (
                    "en",
                    "Check for updates",
                    [
                        "Refresh now",
                        "Settings...",
                        "Check for updates",
                        "About...",
                        "Exit",
                    ],
                ),
                (
                    "vi",
                    "Có bản mới 0.1.4...",
                    [
                        "Làm mới ngay",
                        "Cài đặt...",
                        "Có bản mới 0.1.4...",
                        "Giới thiệu...",
                        "Thoát",
                    ],
                ),
            ] {
                let ctx = lato_context(scale);
                let mut bottom = 0.0;
                let mut pass = |events: Vec<egui::Event>| {
                    let mut clicked = None;
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(CONTEXT_MENU_WIDTH, CONTEXT_MENU_HEIGHT),
                        )),
                        events,
                        ..Default::default()
                    };
                    let output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(context_menu_frame())
                            .show(ctx, |ui| {
                                context_menu_style(ui);
                                clicked = context_menu_items(ui, language, update);
                                bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
                            });
                    });
                    (output, clicked)
                };
                pass(Vec::new());
                let (output, clicked) = pass(Vec::new());
                assert_eq!(clicked, None);
                let texts = panel_texts(&output);
                let labels: Vec<&str> = texts.iter().map(|text| text.0.as_str()).collect();
                assert_eq!(labels, expected);
                assert!(texts
                    .windows(2)
                    .all(|pair| pair[0].1.bottom() < pair[1].1.top()));
                for ((_, rect, _), item) in texts.iter().zip([
                    MenuItem::Refresh,
                    MenuItem::Settings,
                    MenuItem::CheckUpdates,
                    MenuItem::About,
                    MenuItem::Exit,
                ]) {
                    let clicks = click_events(rect.center())
                        .into_iter()
                        .filter_map(|event| pass(vec![event]).1)
                        .collect::<Vec<_>>();
                    assert_eq!(clicks, [item]);
                }
                // The same margin below the last item as above the first.
                assert!(
                    (bottom - (CONTEXT_MENU_HEIGHT - 16.0)).abs() <= 1.0,
                    "{bottom} at {scale}"
                );
            }
        }
    }

    #[test]
    fn outside_left_click_closes_only_a_menu_open_before_the_click() {
        assert!(outside_click_closes_menu(1_000, Some(200), false));
        // On the menu, its hover popup or the tray icon.
        assert!(!outside_click_closes_menu(1_000, Some(200), true));
        // A click recorded before the menu opened must not close it when it
        // is processed a frame later.
        assert!(!outside_click_closes_menu(1_000, Some(1_100), false));
        // The menu already closed itself, e.g. by choosing an item.
        assert!(!outside_click_closes_menu(1_000, None, false));
        assert!(point_in_rect((10, 20), (0.0, 0.0, 100.0, 50.0)));
        assert!(!point_in_rect((100, 20), (0.0, 0.0, 100.0, 50.0)));
        assert!(!point_in_rect((-1, 20), (0.0, 0.0, 100.0, 50.0)));
    }

    /// Input of a primary click at `point`: move, press, release.
    pub(crate) fn click_events(point: egui::Pos2) -> [egui::Event; 3] {
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        [
            egui::Event::PointerMoved(point),
            button(true),
            button(false),
        ]
    }

    /// The round header buttons, from their painted circles.
    fn round_circles(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Rect> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.corner_radius == egui::CornerRadius::same(12)
                        && (rect.rect.width() - ROUND_BUTTON_SIZE).abs() < 1.5
                        && (rect.rect.height() - ROUND_BUTTON_SIZE).abs() < 1.5 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn main_window_header_buttons_match_and_do_one_thing_each() {
        let settings = Settings {
            city: "Hanoi".into(),
            ..Settings::default()
        };
        let snapshot = panel_snapshot(false);
        for scale in [1.0_f32, 1.25, 1.5] {
            for snapshot in [None, Some(&snapshot)] {
                let panel = WeatherPanel {
                    settings: &settings,
                    snapshot,
                    location: "Tên thành phố rất dài ".repeat(8),
                    footer: String::new(),
                    failed: false,
                    cities_open: false,
                    maximized: false,
                    radius: board_radius(false),
                    motion: false,
                    update: None,
                    now: chrono::Utc::now(),
                };
                let size = egui::vec2(840.0, 480.0);
                let header = panel_layout(egui::Rect::from_min_size(egui::Pos2::ZERO, size)).header;
                let ctx = lato_context(scale);
                run_panel(&ctx, size, &panel, Vec::new());
                let output = run_panel(&ctx, size, &panel, Vec::new());
                // Refresh, Settings, minimize, close. Maximize is temporarily removed.
                let circles = round_circles(&output.shapes);
                assert_eq!(circles.len(), 4, "{circles:?}");
                let near = |a: f32, b: f32| (a - b).abs() <= 1.01;
                for circle in &circles {
                    assert!(near(circle.center().y, header.center().y));
                    assert!(near(circle.width(), circle.height()));
                    assert!(near(circle.width(), circles[3].width()));
                }
                assert!(near(circles[0].left(), header.left()));
                assert!(near(circles[3].right(), header.right()));
                for pair in circles[1..].windows(2) {
                    assert!(near(pair[1].left() - pair[0].right(), ROUND_BUTTON_GAP));
                }

                let click = |point: egui::Pos2| {
                    let mut seen = PanelActions::default();
                    for event in click_events(point) {
                        let input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            events: vec![event],
                            ..Default::default()
                        };
                        let _ = ctx.run(input, |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(
                                ctx,
                                |ui| {
                                    apply_liquid_glass_visuals(ui);
                                    let actions =
                                        weather_panel(ui, &panel, 1.0, &Default::default());
                                    seen.close |= actions.close;
                                    seen.drag |= actions.drag;
                                    seen.minimize |= actions.minimize;
                                    seen.maximize |= actions.maximize;
                                    seen.refresh |= actions.refresh;
                                    seen.open_settings |= actions.open_settings;
                                    seen.toggle_cities |= actions.toggle_cities;
                                },
                            );
                        });
                    }
                    seen
                };
                let expected = [
                    PanelActions {
                        refresh: true,
                        ..PanelActions::default()
                    },
                    PanelActions {
                        open_settings: true,
                        ..PanelActions::default()
                    },
                    PanelActions {
                        minimize: true,
                        ..PanelActions::default()
                    },
                    PanelActions {
                        close: true,
                        ..PanelActions::default()
                    },
                ];
                for (circle, expected) in circles.iter().zip(expected) {
                    assert_eq!(click(circle.center()), expected);
                }
                // The city name opens the list and nothing else.
                assert_eq!(
                    click(header.center()),
                    PanelActions {
                        toggle_cities: true,
                        ..PanelActions::default()
                    }
                );
                // Even the longest city name and its chevron stay clear.
                for (text, rect, _) in panel_texts(&output) {
                    if text.contains("Tên") {
                        assert!(rect.right() + 25.0 <= circles[1].left(), "{rect:?}");
                        assert!(rect.left() >= circles[0].right(), "{rect:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn main_window_drags_only_from_empty_areas() {
        let settings = Settings {
            city: "Hanoi".into(),
            ..Settings::default()
        };
        let snapshot = panel_snapshot(false);
        let size = egui::vec2(840.0, 480.0);
        let layout = panel_layout(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
        let header = layout.header;
        for snapshot in [None, Some(&snapshot)] {
            let panel = WeatherPanel {
                settings: &settings,
                snapshot,
                location: "Hà Nội".into(),
                footer: "Cập nhật".into(),
                failed: false,
                cities_open: false,
                maximized: false,
                radius: board_radius(false),
                motion: false,
                update: None,
                now: chrono::Utc::now(),
            };
            let press = |point: egui::Pos2| {
                let ctx = lato_context(1.25);
                run_panel(&ctx, size, &panel, Vec::new());
                run_panel(&ctx, size, &panel, Vec::new());
                let mut drag = false;
                for event in click_events(point) {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        events: vec![event],
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                drag |= weather_panel(ui, &panel, 1.0, &Default::default()).drag
                            });
                    });
                }
                drag
            };
            let y = header.center().y;
            for point in [
                egui::pos2(header.left() + 120.0, y),
                egui::pos2(header.right() - 160.0, y),
                egui::pos2(header.center().x, 4.0),
                layout.current.center_top() + egui::vec2(0.0, 40.0),
                layout.footer.center(),
                egui::pos2(6.0, 240.0),
            ] {
                assert!(press(point), "{point:?}");
            }
            let last = header.right() - ROUND_BUTTON_SIZE / 2.0;
            for x in [
                header.left() + ROUND_BUTTON_SIZE / 2.0,
                last,
                last - 16.0,
                last - 32.0,
                last - 64.0,
                header.center().x,
                // The chevron.
                header.center().x + 45.0,
            ] {
                assert!(!press(egui::pos2(x, y)), "{x}");
            }
            if snapshot.is_some() {
                assert!(!press(layout.hourly.center()));
                assert!(!press(layout.daily.center()));
                assert!(!press(layout.daily.left_top() + egui::vec2(20.0, 10.0)));
            } else {
                let middle = (layout.current.top() + layout.current.bottom()) / 2.0;
                assert!(!press(egui::pos2(header.center().x, middle + 52.0)));
            }
        }
    }

    #[test]
    fn dragging_a_strip_scrolls_it_and_not_the_window() {
        let settings = Settings {
            city: "Hanoi".into(),
            ..Settings::default()
        };
        let snapshot = panel_snapshot(false);
        let panel = WeatherPanel {
            settings: &settings,
            snapshot: Some(&snapshot),
            location: "Hà Nội".into(),
            footer: String::new(),
            failed: false,
            cities_open: false,
            maximized: false,
            radius: board_radius(false),
            motion: false,
            update: None,
            now: snapshot.updated_at,
        };
        let size = egui::vec2(840.0, 480.0);
        let ctx = lato_context(1.25);
        let from = panel_layout(egui::Rect::from_min_size(egui::Pos2::ZERO, size))
            .hourly
            .center();
        let [moved, press, _] = click_events(from);
        // The scale and the strip's own size settle in the first frames.
        for _ in 0..5 {
            run_panel(&ctx, size, &panel, Vec::new());
        }
        run_panel(&ctx, size, &panel, vec![moved]);
        run_panel(&ctx, size, &panel, vec![press]);
        let mut output = run_panel(&ctx, size, &panel, Vec::new());
        let first = |output: &egui::FullOutput| {
            panel_texts(output).iter().any(|(text, ..)| text == "20:00")
        };
        assert!(first(&output));
        for step in 1..=10 {
            let point = from - egui::vec2(step as f32 * 20.0, 0.0);
            run_panel(&ctx, size, &panel, vec![egui::Event::PointerMoved(point)]);
        }
        output = run_panel(&ctx, size, &panel, Vec::new());
        assert!(!first(&output));
    }

    #[test]
    fn dragged_window_stays_in_the_work_area() {
        // 2560x1440 at 125%, in physical pixels as while dragging.
        let area = (0.0, 0.0, 2560.0, 1380.0);
        let size = (1050.0, 600.0);
        assert_eq!(clamp_to_area(area, (300.0, 200.0), size), (300.0, 200.0));
        assert_eq!(clamp_to_area(area, (-90.0, -5.0), size), (0.0, 0.0));
        assert_eq!(clamp_to_area(area, (2400.0, 1300.0), size), (1510.0, 780.0));
        // A second monitor on the left; a window larger than the area.
        let left = (-1920.0, 0.0, 0.0, 1040.0);
        assert_eq!(clamp_to_area(left, (-300.0, 50.0), size), (-1050.0, 50.0));
        assert_eq!(
            clamp_to_area((0.0, 0.0, 800.0, 500.0), (90.0, 90.0), size),
            (0.0, 0.0)
        );
    }

    #[test]
    fn glass_is_opaque_until_blur_is_confirmed_and_keeps_text_readable() {
        assert_eq!(glass_fade(0, 10_000), 0.0);
        assert_eq!(glass_fade(1_000, 1_000), 0.0);
        assert_eq!(glass_fade(1_000, 2_000), 1.0);
        // No confirmed blur: exactly the previous opaque colours.
        assert_eq!(glass_tint(0.0), egui::Color32::from_rgb(10, 10, 10));
        assert_eq!(glass_card_fill(0.0), egui::Color32::from_rgb(22, 26, 34));
        // Worst case, a blurred pure white page: WCAG AA for the dimmest text.
        let luminance = |value: f32| {
            let value = value / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        let tint = glass_tint(1.0);
        let background = tint.r() as f32 + 255.0 * (1.0 - tint.a() as f32 / 255.0);
        let contrast =
            (luminance(flyout_palette::MUTED().r() as f32) + 0.05) / (luminance(background) + 0.05);
        assert!(contrast >= 4.5, "contrast {contrast}");
    }

    /// Shows small windows on the real desktop for a few seconds, so it is
    /// not part of the normal run:
    /// `cargo test native_glass -- --ignored --nocapture`
    #[test]
    #[ignore = "opens windows on the desktop"]
    fn native_glass_blurs_stays_glued_and_does_not_flicker() {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::Graphics::Gdi::*;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        const X: i32 = 300;
        const Y: i32 = 200;
        const SIZE: i32 = 320;
        const NO_REDIRECTION: u32 = 0x0020_0000;

        unsafe fn window(ex_style: u32) -> HWND {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let hwnd = CreateWindowExW(
                ex_style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                X,
                Y,
                SIZE,
                SIZE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            hwnd
        }
        unsafe fn pump(ms: u64) {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        // Black/white 6 px stripes stand in for sharp text.
        unsafe fn stripes(hwnd: HWND) {
            let dc = GetDC(hwnd);
            for index in 0..=(SIZE / 6) {
                let rect = RECT {
                    left: index * 6,
                    top: 0,
                    right: index * 6 + 6,
                    bottom: SIZE,
                };
                let stock = if index % 2 == 0 {
                    BLACK_BRUSH
                } else {
                    WHITE_BRUSH
                };
                FillRect(dc, &rect, GetStockObject(stock) as HBRUSH);
            }
            ReleaseDC(hwnd, dc);
        }
        // Composed screen pixels of the middle row of the test window only.
        unsafe fn row() -> Vec<i32> {
            let screen = GetDC(std::ptr::null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, 120, 1);
            let old = SelectObject(memory, bitmap as _);
            BitBlt(memory, 0, 0, 120, 1, screen, X + 100, Y + 160, SRCCOPY);
            let values = (0..120)
                .map(|x| (GetPixel(memory, x, 0) & 0xFF) as i32)
                .collect();
            SelectObject(memory, old);
            DeleteObject(bitmap as _);
            DeleteDC(memory);
            ReleaseDC(std::ptr::null_mut(), screen);
            values
        }
        fn contrast(row: &[i32]) -> i32 {
            row.iter().max().unwrap() - row.iter().min().unwrap()
        }

        unsafe {
            SetProcessDPIAware();
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            for (surface, topmost) in [
                (GlassSurface::Flyout, false),
                (GlassSurface::About, false),
                (GlassSurface::ContextMenu, true),
            ] {
                let name = surface.label();
                let band = if topmost { HWND_TOPMOST } else { HWND_TOP };
                let behind = window(0);
                let target = window(NO_REDIRECTION);
                SetWindowPos(behind, band, 0, 0, 0, 0, flags);
                pump(50);
                stripes(behind);
                pump(250);
                let sharp = contrast(&row());
                SetWindowPos(target, band, 0, 0, 0, 0, flags);
                show_glass_backdrop(surface, target, 1.0, [0.0, 0.0], 22.0);
                pump(900);
                let pixels = row();
                let blurred = contrast(&pixels);
                let mean = pixels.iter().sum::<i32>() / pixels.len() as i32;
                println!("{name}: stripe contrast sharp={sharp} glass={blurred} mean={mean}");
                // Real blur averages the stripes to grey; the dark safety
                // layer (10) would mean Windows supplied no backdrop.
                assert!(mean > 40, "only the solid layer is showing: {mean}");
                assert!(sharp > 200, "stripes not visible, desktop covered/locked?");
                assert!(blurred < 40, "background still sharp: {blurred}");
                assert_ne!(
                    GLASS_ACTIVE_SINCE[surface as usize].load(Ordering::SeqCst),
                    0
                );
                assert_eq!(window_is_topmost(target), topmost);

                // Idle for a second: no native call and no pixel change.
                let calls = HOST_BACKDROP_PLACEMENTS.load(Ordering::SeqCst);
                let reference = row();
                let mut drift = 0;
                for _ in 0..40 {
                    pump(25);
                    for (a, b) in reference.iter().zip(row()) {
                        drift = drift.max((a - b).abs());
                    }
                }
                let idle = HOST_BACKDROP_PLACEMENTS.load(Ordering::SeqCst) - calls;
                println!("{name}: idle native calls={idle} max pixel drift={drift}");
                assert_eq!(idle, 0);
                assert!(drift <= 3);

                // Another window wedges itself between card and blur.
                SetWindowPos(behind, target, 0, 0, 0, 0, flags);
                let start = Instant::now();
                while contrast(&row()) >= 40 && start.elapsed() < Duration::from_secs(1) {
                    pump(1);
                }
                println!("{name}: re-glued after {} ms", start.elapsed().as_millis());
                pump(200);
                assert!(contrast(&row()) < 40);

                // Another app comes to the front: the card and its blur both
                // stay behind it, and coming back restores them.
                SetWindowPos(behind, band, 0, 0, 0, 0, flags);
                pump(300);
                assert!(contrast(&row()) > 200, "card or blur over the other app");
                assert_eq!(window_is_topmost(target), topmost);
                SetWindowPos(target, band, 0, 0, 0, 0, flags);
                pump(300);
                assert!(contrast(&row()) < 40, "card did not come back");

                // Closing the window turns the glass off without a command.
                ShowWindow(target, SW_HIDE);
                pump(150);
                assert_eq!(
                    GLASS_ACTIVE_SINCE[surface as usize].load(Ordering::SeqCst),
                    0
                );
                assert!(contrast(&row()) > 200, "blur left behind");
                hide_glass_backdrop(surface);
                pump(50);
                DestroyWindow(target);
                DestroyWindow(behind);
            }
        }
    }

    #[test]
    fn dark_liquid_glass_is_frosted_neutral_with_white_text() {
        // Control/input washes are white: premultiplied channels equal
        // alpha. The card itself is smoked neutral grey, so its channels
        // are equal to each other but below alpha.
        for color in [
            flyout_palette::DIVIDER(),
            flyout_palette::CONTROL(),
            flyout_palette::CONTROL_HOVER(),
            flyout_palette::CONTROL_ACTIVE(),
            flyout_palette::INPUT(),
        ] {
            assert_eq!(color.r(), color.a());
            assert_eq!(color.g(), color.a());
            assert_eq!(color.b(), color.a());
        }
        // The rim follows the Windows accent. Without one it is a neutral
        // light grey, a little translucent.
        let rim = flyout_palette::CARD_STROKE();
        assert!(rim.r() == rim.g() && rim.g() == rim.b());
        assert!(rim.r() >= 200 && rim.r() <= rim.a());
        assert_eq!(flyout_palette::CARD().r(), flyout_palette::CARD().g());
        assert_eq!(flyout_palette::CARD().g(), flyout_palette::CARD().b());
        assert_eq!(flyout_palette::CARD().a(), 255);
        assert!(flyout_palette::INPUT().a() <= 72);
        assert!(flyout_palette::CONTROL_ACTIVE().a() <= 112);
        // Text/icon colours are white or off-white neutral, never black
        // text on the frost and never coloured accents.
        for color in [
            flyout_palette::PRIMARY(),
            flyout_palette::SECONDARY(),
            flyout_palette::MUTED(),
            flyout_palette::RAIN(),
            flyout_palette::SUN(),
            flyout_palette::CLOUD(),
            flyout_palette::CLOUD_DARK(),
        ] {
            assert_eq!(color.r(), color.g());
            assert_eq!(color.g(), color.b());
            assert!(color.r() >= 210);
        }
        assert!(flyout_palette::CONTROL().a() < flyout_palette::CONTROL_HOVER().a());
        assert!(flyout_palette::CONTROL_HOVER().a() < flyout_palette::CONTROL_ACTIVE().a());
    }

    #[test]
    fn theme_defaults_to_dark_and_normalizes_choices() {
        // A settings file from before themes existed keeps the dark look.
        let old: Settings = toml::from_str("city = \"Hanoi\"").unwrap();
        assert_eq!(old.theme, "dark");
        for (input, expected) in [
            ("light", "light"),
            (" Sáng ", "light"),
            ("dark", "dark"),
            ("Tối", "dark"),
            ("system", "system"),
            ("auto", "system"),
            ("Theo Windows", "system"),
            ("sepia", "dark"),
        ] {
            let mut settings = Settings {
                theme: input.into(),
                ..Settings::default()
            };
            settings.normalize();
            assert_eq!(settings.theme, expected, "{input}");
        }
        assert!(theme_is_light("light"));
        assert!(!theme_is_light("dark"));
        assert!(!theme_is_light("unknown"));
    }

    #[test]
    fn windows_accent_dwords_are_decoded_in_the_right_byte_order() {
        // DWM/Explorer accent: 0xAABBGGRR, so this is RGB(0, 120, 215).
        assert_eq!(
            accent_from_abgr(0xFFD7_7800),
            Some(egui::Color32::from_rgb(0, 120, 215))
        );
        // DwmGetColorizationColor: 0xAARRGGBB for the same colour.
        assert_eq!(
            accent_from_argb(0xFF00_78D7),
            Some(egui::Color32::from_rgb(0, 120, 215))
        );
        assert_eq!(accent_from_abgr(0), None);
        assert_eq!(accent_from_argb(0xFF00_0000), None);
    }

    #[test]
    fn light_and_dark_themes_share_the_dark_temperature_stops() {
        // One shared palette: light theme must not deepen or re-hue the
        // hourly columns, daily gradient bars or hover popup columns.
        assert_eq!(
            TEMPERATURE_COLORS,
            [
                (0.0, [190, 235, 255]),
                (10.0, [96, 190, 255]),
                (18.0, [16, 224, 160]),
                (24.0, [255, 208, 32]),
                (30.0, [255, 138, 32]),
                (38.0, [255, 48, 40]),
            ]
        );
    }

    #[test]
    fn vietnamese_font_candidates_cover_windows_system_fonts() {
        let files: Vec<&str> = VIETNAMESE_FONT_CANDIDATES
            .iter()
            .map(|(_, file)| *file)
            .collect();
        assert_eq!(files[0], "segoeui.ttf");
        assert!(files.contains(&"SegUIVar.ttf"));
        assert!(files.contains(&"arial.ttf"));
        assert!(files.contains(&"tahoma.ttf"));
        assert!(windows_fonts_dir().ends_with("Fonts"));
    }
}
