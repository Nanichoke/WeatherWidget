//! Settings of the classic board: a drawer at the right side of the board itself,
//! below its header. Unlike the panel of the circle it also has the cities, which
//! here belong to the draft like everything else and wait for Save.

use super::*;

/// From the drawer to the right and to the lower edge of the board.
const MARGIN: f32 = 12.0;
/// Title and close button, with the line below them.
const HEAD: f32 = 44.0;
/// Message and Save, which do not scroll.
const FOOT: f32 = 76.0;
/// From the edge of the drawer to its controls.
const SIDE: f32 = 14.0;
const GAP: f32 = 12.0;
const RADIUS: u8 = 16;
/// Share of its width that the drawer moves while it fades in.
const SLIDE: f32 = 0.25;
/// Opacity of the forecast behind the open drawer.
const DIMMED: f32 = 0.55;

/// What the board below has to know about the drawer.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Drawer {
    /// It is open, or on its way in.
    pub(crate) showing: bool,
    /// Share of its way, from 0 to 1.
    open: f32,
    /// Its place at this moment, if any of it is seen.
    pub(crate) rect: Option<Rect>,
    /// It was closed with the keyboard, which goes back to the gear.
    pub(crate) focus_gear: bool,
}

impl Drawer {
    /// Dims what is behind the drawer. Where the drawer lies, neither clicks nor
    /// the wheel reach it.
    pub(crate) fn cover(&self, ui: &mut egui::Ui) {
        let Some(rect) = self.rect else {
            return;
        };
        ui.multiply_opacity(egui::lerp(1.0..=DIMMED, self.open));
        let pointer = ui.input(|input| input.pointer.latest_pos());
        if pointer.is_some_and(|pointer| rect.contains(pointer)) {
            freeze_ui(ui);
        }
    }

    /// The part of a line of text that the drawer leaves free.
    pub(crate) fn beside(&self, line: Rect) -> Rect {
        let Some(rect) = self.rect else {
            return line;
        };
        line.with_max_x(egui::lerp(line.right()..=rect.left() - MARGIN, self.open))
    }
}

/// Where the open drawer is: a bit less than half of the usual board, never more
/// than 70 % of a narrow one, and always inside.
pub(crate) fn place(window: Rect) -> Rect {
    let width = (window.width() * 0.43)
        .clamp(356.0, 500.0)
        .min(window.width() * 0.7);
    let corner = window.max - Vec2::splat(MARGIN);
    Rect::from_min_max(
        pos2(corner.x - width, window.top() + PANEL_HEADER_HEIGHT),
        corner,
    )
}

/// Of the frame before.
#[derive(Debug, Default, Clone, Copy)]
struct Before {
    time: f64,
    showing: bool,
    /// The keyboard was in the drawer.
    keyboard: bool,
    results: bool,
}

/// The classic board with its Settings.
pub(crate) fn board(
    ui: &mut egui::Ui,
    panel: &WeatherPanel<'_>,
    state: BoardState,
    editors: &mut BoardEditors,
    glass: f32,
) -> (PanelActions, BoardActions) {
    let mut asked = BoardActions::default();
    let window = ui.max_rect();
    if window.width() < PANEL_MIN_SIZE[0] || window.height() < PANEL_MIN_SIZE[1] {
        return (PanelActions::default(), asked);
    }
    let showing = state.panel == Some(Tool::Settings);
    let seconds = if panel.motion {
        motion::PANEL_SECONDS
    } else {
        0.0
    };
    let goal = if showing { 1.0 } else { 0.0 };
    let id = egui::Id::new("classic-settings");
    let open = motion::glide(ui.ctx(), id, goal, seconds);
    let now = ui.input(|input| input.time);
    // Not from the last time that the board was open.
    let before = ui
        .data(|data| data.get_temp::<Before>(id.with("before")))
        .filter(|before| (0.0..1.0).contains(&(now - before.time)))
        .unwrap_or_default();

    let place = place(window);
    let slide = vec2(place.width() * SLIDE * (1.0 - open), 0.0);
    let drawer = Drawer {
        showing,
        open,
        rect: (open > 0.0).then(|| place.translate(slide)),
        focus_gear: before.keyboard && !showing,
    };
    let actions = weather_panel(ui, panel, glass, &drawer);
    if let Some(rect) = drawer.rect {
        let builder = egui::UiBuilder::new()
            .id_salt("settings-drawer")
            .max_rect(rect);
        ui.scope_builder(builder, |ui| {
            // It comes from behind the edge, and never over a round corner.
            let clip = window.with_max_x(window.right() - 4.0);
            ui.set_clip_rect(ui.clip_rect().intersect(clip));
            ui.multiply_opacity(open);
            if !showing {
                freeze_ui(ui);
            }
            let first = showing && !before.showing;
            let searched = first || !before.results;
            let editor = &mut editors.settings;
            asked.close_panel = form(ui, rect, editor, &editors.actions, [first, searched]);
        });
    }
    let layout = panel_layout(window);
    let focused = ui.memory(|memory| memory.focused());
    let focused = focused.and_then(|focused| ui.ctx().read_response(focused));
    let before = Before {
        time: now,
        showing,
        keyboard: showing
            && focused.is_some_and(|focused| !layout.header.contains(focused.rect.center())),
        results: !editors.settings.results.is_empty(),
    };
    ui.data_mut(|data| data.insert_temp(id.with("before"), before));
    (actions, asked)
}

/// The drawer itself in `rect`. `first` is its first frame, `searched` tells that
/// there were no results before. True when its close button was clicked.
pub(crate) fn form(
    ui: &mut egui::Ui,
    rect: Rect,
    editor: &mut SettingsEditor,
    actions: &Sender<SettingsAction>,
    [first, searched]: [bool; 2],
) -> bool {
    // The form follows the language of the draft, as a preview.
    let lang = editor.draft.language.clone();
    ui.interact(
        rect,
        ui.id().with("drawer"),
        egui::Sense::CLICK | egui::Sense::DRAG,
    );
    let corner = egui::CornerRadius::same(RADIUS);
    let painter = ui.painter();
    // Dense in both themes: the forecast behind it must not disturb the text.
    painter.rect_filled(rect, corner, flyout_palette::CARD().gamma_multiply(0.97));
    painter.rect_filled(rect, corner, glass_card_fill(1.0));
    painter.rect_stroke(
        rect.shrink(0.5),
        corner,
        egui::Stroke::new(1.0_f32, accent_border(false)),
        egui::StrokeKind::Inside,
    );
    apply_panel_style(ui);

    let row = |top: f32, height: f32| {
        Rect::from_min_max(
            pos2(rect.left() + SIDE, top),
            pos2(rect.right() - SIDE, top + height),
        )
    };
    let line = |ui: &egui::Ui, y: f32| {
        let line = row(y, 1.0);
        ui.painter()
            .rect_filled(line, 0.0, flyout_palette::DIVIDER());
    };
    let head = row(rect.top(), HEAD);
    let title = single_line(
        ui.painter(),
        tr(&lang, "Cài đặt", "Settings"),
        18.0,
        flyout_palette::PRIMARY(),
        head.width() - 36.0,
    );
    let left = pos2(head.left(), head.center().y - title.size().y / 2.0);
    ui.painter().galley(left, title, flyout_palette::PRIMARY());
    let close = sized_round_button(
        ui,
        pos2(head.right() - 12.0, head.center().y),
        ROUND_BUTTON_SIZE,
        RoundIcon::Close,
        true,
        tr(&lang, "Đóng Cài đặt (Esc)", "Close Settings (Esc)"),
    )
    .clicked();
    line(ui, head.bottom());

    let foot = rect.bottom() - FOOT;
    // The scroll bar is in the margin beside the controls.
    let list = Rect::from_min_max(
        pos2(rect.left() + 3.0, head.bottom() + 1.0),
        pos2(rect.right() - 3.0, foot),
    );
    if list.is_positive() {
        let builder = egui::UiBuilder::new().id_salt("form").max_rect(list);
        ui.scope_builder(builder, |ui| {
            ui.visuals_mut().clip_rect_margin = 0.0;
            // There is more below: the bar must be seen without the pointer.
            ui.spacing_mut().scroll.dormant_handle_opacity = 0.5;
            let mut area = egui::ScrollArea::vertical()
                .id_salt("drawer-form")
                .auto_shrink([false, false]);
            if first {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                let inner = ui.max_rect().shrink2(vec2(SIDE - 3.0, 0.0));
                let builder = egui::UiBuilder::new().id_salt("rows").max_rect(inner);
                ui.scope_builder(builder, |ui| {
                    ui.add_space(GAP);
                    rows(ui, editor, actions, searched);
                    ui.add_space(GAP);
                });
            });
        });
    }

    line(ui, foot);
    let hint = tr(
        &lang,
        "Thay đổi chỉ được giữ khi bấm Lưu.",
        "Changes are kept only after Save.",
    );
    paint_status(ui, row(foot + 9.0, SETTINGS_CAPTION_HEIGHT), editor, hint);
    save_button(ui, row(foot + 33.0, GLASS_BUTTON_HEIGHT), editor, actions);
    close
}

/// What scrolls.
fn rows(
    ui: &mut egui::Ui,
    editor: &mut SettingsEditor,
    actions: &Sender<SettingsAction>,
    searched: bool,
) {
    let lang = editor.draft.language.clone();
    let place = EditorPlace::Settings;
    let caption = |ui: &mut egui::Ui, text: &str| {
        let row = settings_row(ui, SETTINGS_CAPTION_HEIGHT);
        settings_caption(ui, row.center(), text);
        ui.add_space(SETTINGS_CAPTION_GAP);
    };
    settings_options(ui, &mut editor.draft, GAP);

    caption(
        ui,
        tr(&lang, "Tìm để thêm thành phố", "Search to add a city"),
    );
    let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
    let hint = tr(
        &lang,
        "Thành phố, vùng hoặc quốc gia",
        "City, region, or country",
    );
    city_search_row(ui, row, editor, place, actions, hint);
    ui.add_space(GAP);

    if editor.results.is_empty() {
        caption(ui, tr(&lang, "Thành phố đã lưu", "Saved cities"));
        settings_city_list(ui, editor, &lang);
    } else {
        if searched {
            // Otherwise they would come up below the visible part.
            ui.scroll_to_rect(row.expand(3.0), Some(egui::Align::TOP));
        }
        let text = tr(
            &lang,
            "Chọn một kết quả để thêm vào danh sách:",
            "Select a result to add it to the list:",
        );
        caption(ui, text);
        let mut chosen = None;
        for (index, result) in editor.results.iter().enumerate() {
            let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
            if result_row(ui, row, index, &result.display_name()) {
                chosen = Some(SavedCity::from_search(result));
            }
            ui.add_space(LIST_ROW_GAP);
        }
        if let Some(city) = chosen {
            editor.add_city(city, None);
            ui.ctx().request_repaint();
        }
    }
    ui.add_space(GAP);

    let row = settings_row(ui, GLASS_BUTTON_HEIGHT);
    location_button(ui, row, editor, place, actions);
    ui.add_space(GAP);
    let row = settings_row(ui, SETTINGS_CHECK_HEIGHT);
    startup_checkbox(ui, row, editor);
}
