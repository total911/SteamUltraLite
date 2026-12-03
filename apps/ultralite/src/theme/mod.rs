use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};

pub const GRAY: Color32 = Color32::from_rgb(192, 192, 192);
pub const WHITE: Color32 = Color32::WHITE;
pub const NAVY: Color32 = Color32::from_rgb(0, 0, 128);
pub const DARK: Color32 = Color32::BLACK;
pub const EDGE: Color32 = Color32::from_rgb(128, 128, 128);
pub const TABLE_ROW_HEIGHT: f32 = 22.0;

pub fn apply(ctx: &egui::Context) {
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\tahoma.ttf") {
        let mut fonts = FontDefinitions::default();
        fonts
            .font_data
            .insert("tahoma".into(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "tahoma".into());
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(egui::Theme::Light);
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(17.0));
    style.spacing.item_spacing = egui::vec2(4.0, 4.0);
    style.spacing.button_padding = egui::vec2(6.0, 3.0);
    style.spacing.interact_size.y = 22.0;
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = GRAY;
    visuals.window_fill = GRAY;
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.window_stroke = Stroke::new(1.0, EDGE);
    visuals.extreme_bg_color = WHITE;
    visuals.text_edit_bg_color = Some(WHITE);
    visuals.faint_bg_color = WHITE;
    visuals.selection.bg_fill = NAVY;
    visuals.selection.stroke = Stroke::new(1.0, WHITE);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::ZERO;
        widget.bg_stroke = Stroke::new(1.0, EDGE);
        widget.fg_stroke = Stroke::new(1.0, DARK);
        widget.expansion = 0.0;
    }
    visuals.widgets.noninteractive.bg_fill = GRAY;
    visuals.widgets.inactive.bg_fill = GRAY;
    visuals.widgets.inactive.weak_bg_fill = GRAY;
    visuals.widgets.hovered.bg_fill = WHITE;
    visuals.widgets.active.bg_fill = NAVY;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, WHITE);
    visuals.widgets.open.weak_bg_fill = NAVY;
    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Light, style);
}

pub fn button(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let response = ui.add(egui::Button::new(text));
    bevel(ui, response.rect, !response.is_pointer_button_down_on());
    response
}

pub fn enabled_button(
    ui: &mut egui::Ui,
    enabled: bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new(text));
    bevel(ui, response.rect, !response.is_pointer_button_down_on());
    response
}

pub struct Dialog<'a> {
    title: String,
    window: egui::Window<'a>,
    close_button: bool,
}

pub fn dialog<'a>(title: &str) -> Dialog<'a> {
    let window = egui::Window::new(
        egui::RichText::new(title.to_owned())
            .color(NAVY)
            .size(13.0)
            .strong(),
    )
    .frame(
        egui::Frame::new()
            .inner_margin(6)
            .fill(GRAY)
            .stroke(Stroke::new(1.0, DARK)),
    )
    .title_frame(
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(4, 2))
            .fill(NAVY),
    )
    .resizable(false)
    .collapsible(false)
    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO);
    Dialog {
        title: title.to_owned(),
        window,
        close_button: false,
    }
}

impl<'a> Dialog<'a> {
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.window = self.window.open(open);
        self.close_button = true;
        self
    }

    pub fn anchor(mut self, align: egui::Align2, offset: egui::Vec2) -> Self {
        self.window = self.window.anchor(align, offset);
        self
    }

    pub fn collapsible(mut self, value: bool) -> Self {
        self.window = self.window.collapsible(value);
        self
    }

    pub fn resizable(mut self, value: bool) -> Self {
        self.window = self.window.resizable(value);
        self
    }

    pub fn show<R>(
        self,
        ctx: &egui::Context,
        contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<Option<R>>> {
        let response = self.window.show(ctx, contents);
        if let Some(window) = &response {
            let rect = window.response.rect;
            let painter = ctx.layer_painter(window.response.layer_id);
            painter.text(
                egui::pos2(rect.left() + 8.0, rect.top() + 11.0),
                egui::Align2::LEFT_CENTER,
                self.title,
                egui::FontId::proportional(13.0),
                WHITE,
            );
            if self.close_button {
                let close = egui::Rect::from_min_size(
                    egui::pos2(rect.right() - 23.0, rect.top() + 3.0),
                    egui::vec2(18.0, 17.0),
                );
                painter.rect_filled(close, 0.0, GRAY);
                painter.line_segment(
                    [close.left_bottom(), close.left_top()],
                    Stroke::new(1.0, WHITE),
                );
                painter.line_segment(
                    [close.left_top(), close.right_top()],
                    Stroke::new(1.0, WHITE),
                );
                painter.line_segment(
                    [close.right_top(), close.right_bottom()],
                    Stroke::new(1.0, DARK),
                );
                painter.line_segment(
                    [close.right_bottom(), close.left_bottom()],
                    Stroke::new(1.0, DARK),
                );
                let cross = close.shrink(5.0);
                painter.line_segment(
                    [cross.left_top(), cross.right_bottom()],
                    Stroke::new(1.0, DARK),
                );
                painter.line_segment(
                    [cross.right_top(), cross.left_bottom()],
                    Stroke::new(1.0, DARK),
                );
            }
        }
        response
    }
}

pub fn dialog_button(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let response = ui.add(egui::Button::new(text).min_size(egui::vec2(80.0, 23.0)));
    bevel(ui, response.rect, !response.is_pointer_button_down_on());
    response
}

pub fn centered_dialog_button(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - 80.0) / 2.0).max(0.0));
        dialog_button(ui, text)
    })
    .inner
}

pub fn bevel(ui: &egui::Ui, rect: egui::Rect, raised: bool) {
    let (light, dark) = if raised { (WHITE, DARK) } else { (DARK, WHITE) };
    let p = ui.painter();
    let r = rect.shrink(0.5);
    p.line_segment([r.left_bottom(), r.left_top()], Stroke::new(1.0, light));
    p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, light));
    p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, dark));
    p.line_segment([r.right_bottom(), r.left_bottom()], Stroke::new(1.0, dark));
    let inner = rect.shrink(1.5);
    let (inner_light, inner_dark) = if raised {
        (Color32::from_rgb(223, 223, 223), EDGE)
    } else {
        (EDGE, Color32::from_rgb(223, 223, 223))
    };
    p.line_segment(
        [inner.left_bottom(), inner.left_top()],
        Stroke::new(1.0, inner_light),
    );
    p.line_segment(
        [inner.left_top(), inner.right_top()],
        Stroke::new(1.0, inner_light),
    );
    p.line_segment(
        [inner.right_top(), inner.right_bottom()],
        Stroke::new(1.0, inner_dark),
    );
    p.line_segment(
        [inner.right_bottom(), inner.left_bottom()],
        Stroke::new(1.0, inner_dark),
    );
}

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Icon {
    Play,
    Install,
    Update,
    Remove,
    Properties,
    Settings,
}

pub struct Icons {
    large: [egui::TextureHandle; 6],
}

impl Icons {
    pub fn new(ctx: &egui::Context) -> Self {
        let kinds = [
            Icon::Play,
            Icon::Install,
            Icon::Update,
            Icon::Remove,
            Icon::Properties,
            Icon::Settings,
        ];
        let large = std::array::from_fn(|index| {
            ctx.load_texture(
                format!("retro-{}-32", index),
                icon_image(kinds[index], 32),
                egui::TextureOptions::NEAREST,
            )
        });
        Self { large }
    }

    pub fn large(&self, icon: Icon) -> &egui::TextureHandle {
        &self.large[icon as usize]
    }
}

pub fn menu_item(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Button::new(text).frame(false))
}

pub fn enabled_menu_item(
    ui: &mut egui::Ui,
    enabled: bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(text).frame(false))
}

pub fn tab(ui: &mut egui::Ui, label: &str, selected: bool, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(label)
            .frame(false)
            .min_size(egui::vec2(112.0, 25.0)),
    );
    let rect = response.rect;
    let top = rect.top() + if selected { 0.0 } else { 3.0 };
    let painter = ui.painter();
    painter.line_segment(
        [rect.left_bottom(), egui::pos2(rect.left(), top)],
        Stroke::new(1.0, WHITE),
    );
    painter.line_segment(
        [egui::pos2(rect.left(), top), egui::pos2(rect.right(), top)],
        Stroke::new(1.0, WHITE),
    );
    painter.line_segment(
        [egui::pos2(rect.right(), top), rect.right_bottom()],
        Stroke::new(1.0, DARK),
    );
    if !selected {
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, EDGE),
        );
    }
    response
}

pub fn right_aligned_row<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        contents,
    )
    .inner
}

pub fn toolbar_button(ui: &mut egui::Ui, label: &str, icon: Icon, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(72.0, 72.0),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    ui.painter().rect_filled(
        rect,
        0.0,
        if enabled && response.hovered() {
            WHITE
        } else {
            GRAY
        },
    );
    bevel(ui, rect, !response.is_pointer_button_down_on());
    draw_toolbar_icon(
        ui,
        icon,
        egui::pos2(rect.center().x, rect.top() + 23.0),
        enabled,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - 13.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.0),
        if enabled { DARK } else { EDGE },
    );
    response
}

fn draw_toolbar_icon(ui: &egui::Ui, icon: Icon, center: egui::Pos2, enabled: bool) {
    let color = if enabled { DARK } else { EDGE };
    let stroke = Stroke::new(1.5, color);
    let p = ui.painter();
    let at = |x: f32, y: f32| center + egui::vec2(x, y);
    match icon {
        Icon::Play => {
            p.circle_stroke(center, 8.0, stroke);
            p.add(egui::Shape::convex_polygon(
                vec![at(-2.0, -4.0), at(-2.0, 4.0), at(4.0, 0.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Install => {
            p.line_segment([at(0.0, -8.0), at(0.0, 2.0)], stroke);
            p.line_segment([at(-4.0, -2.0), at(0.0, 2.0)], stroke);
            p.line_segment([at(4.0, -2.0), at(0.0, 2.0)], stroke);
            p.line_segment([at(-7.0, 5.0), at(-7.0, 8.0)], stroke);
            p.line_segment([at(-7.0, 8.0), at(7.0, 8.0)], stroke);
            p.line_segment([at(7.0, 8.0), at(7.0, 5.0)], stroke);
        }
        Icon::Update => {
            for (start, end) in [(0.15, 2.9), (3.3, 6.05)] {
                let points = (0..=12)
                    .map(|i| {
                        let angle: f32 = start + (end - start) * i as f32 / 12.0;
                        at(7.0 * angle.cos(), 7.0 * angle.sin())
                    })
                    .collect();
                p.add(egui::Shape::line(points, stroke));
            }
            p.line_segment([at(-7.0, 1.0), at(-7.0, -3.0)], stroke);
            p.line_segment([at(-7.0, 1.0), at(-3.0, 1.0)], stroke);
            p.line_segment([at(7.0, -1.0), at(7.0, 3.0)], stroke);
            p.line_segment([at(7.0, -1.0), at(3.0, -1.0)], stroke);
        }
        Icon::Remove => {
            p.line_segment([at(-7.0, -5.0), at(7.0, -5.0)], stroke);
            p.line_segment([at(-3.0, -8.0), at(3.0, -8.0)], stroke);
            p.line_segment([at(-3.0, -8.0), at(-3.0, -5.0)], stroke);
            p.line_segment([at(3.0, -8.0), at(3.0, -5.0)], stroke);
            p.add(egui::Shape::closed_line(
                vec![at(-5.0, -3.0), at(-4.0, 8.0), at(4.0, 8.0), at(5.0, -3.0)],
                stroke,
            ));
            p.line_segment([at(-2.0, 0.0), at(-2.0, 5.0)], stroke);
            p.line_segment([at(2.0, 0.0), at(2.0, 5.0)], stroke);
        }
        Icon::Settings => {
            let points = (0..32)
                .map(|i| {
                    let angle = std::f32::consts::TAU * i as f32 / 32.0;
                    let radius = if i % 4 == 0 || i % 4 == 1 { 9.0 } else { 7.0 };
                    at(radius * angle.cos(), radius * angle.sin())
                })
                .collect();
            p.add(egui::Shape::closed_line(points, stroke));
            p.circle_stroke(center, 3.0, stroke);
        }
        Icon::Properties => {
            p.add(egui::Shape::closed_line(
                vec![
                    at(-6.0, -8.0),
                    at(4.0, -8.0),
                    at(6.0, -6.0),
                    at(6.0, 8.0),
                    at(-6.0, 8.0),
                ],
                stroke,
            ));
            for y in [-3.0, 0.0, 3.0] {
                p.line_segment([at(-3.0, y), at(3.0, y)], stroke);
            }
        }
    }
}

fn icon_image(icon: Icon, size: usize) -> egui::ColorImage {
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            if icon_pixel(icon, (x * 16 / size) as i32, (y * 16 / size) as i32) {
                let at = (y * size + x) * 4;
                rgba[at..at + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([size, size], &rgba)
}

fn icon_pixel(icon: Icon, x: i32, y: i32) -> bool {
    let dx = x - 7;
    let dy = y - 7;
    let distance = dx * dx + dy * dy;
    match icon {
        Icon::Play => {
            (distance >= 28 && distance <= 45) || ((5..=10).contains(&x) && (y - 7).abs() <= 10 - x)
        }
        Icon::Install => {
            ((x == 7 || x == 8) && (2..=8).contains(&y))
                || ((5..=9).contains(&y) && (x - 7).abs() == y - 5)
                || (y == 12 && (3..=12).contains(&x))
                || (y == 11 && (x == 3 || x == 12))
        }
        Icon::Update => {
            (distance >= 22 && distance <= 38 && !(x >= 9 && y <= 5))
                || (y == 3 && (9..=13).contains(&x))
                || (x == 13 && (3..=7).contains(&y))
        }
        Icon::Remove => {
            (y == 3 && (3..=12).contains(&x))
                || (y == 2 && (6..=9).contains(&x))
                || ((4..=11).contains(&y) && (x == 4 || x == 11))
                || (y == 12 && (5..=10).contains(&x))
                || ((6..=9).contains(&y) && (x == 6 || x == 9))
        }
        Icon::Properties => {
            ((2..=13).contains(&y) && (x == 3 || x == 12))
                || ((3..=12).contains(&x) && (y == 2 || y == 13))
                || ((5..=10).contains(&x) && (y == 6 || y == 9))
        }
        Icon::Settings => {
            (distance >= 9 && distance <= 22)
                || ((x == 7 || x == 8) && (1..=13).contains(&y) && distance >= 20)
                || ((y == 7 || y == 8) && (1..=13).contains(&x) && distance >= 20)
                || ((x - y).abs() <= 1 && (x <= 3 || x >= 11) && distance >= 20)
                || ((x + y - 14).abs() <= 1 && (x <= 3 || x >= 11) && distance >= 20)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn right_aligned_row_keeps_dialog_compact() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1120.0, 760.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ctx| {
            let window = dialog("Аккаунт Steam")
                .show(ctx, |ui| {
                    ui.label("Получение библиотеки Steam…");
                    ui.add_space(12.0);
                    centered_dialog_button(ui, "Отмена");
                })
                .unwrap();
            assert!((80.0..150.0).contains(&window.response.rect.height()));
        });
        output.textures_delta.clear();
    }
    #[test]
    fn right_aligned_row_keeps_tabs_visible() {
        let ctx = egui::Context::default();
        apply(&ctx);
        for (width, height) in [(640.0, 480.0), (920.0, 620.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let tab = tab(ui, "Установленные", true, true);
                        let search = right_aligned_row(ui, |ui| ui.label("Поиск:"));
                        assert!((tab.rect.center().y - search.rect.center().y).abs() < 5.0);
                    });
                    let list = ui.label("Список игр");
                    assert!(list.rect.top() < 80.0, "{width}×{height}: список вне окна");
                });
            });
            output.textures_delta.clear();
        }
    }
    #[test]
    fn theme_renders_cyrillic_at_supported_dpi_scales() {
        let ctx = egui::Context::default();
        apply(&ctx);

        for scale in [1.0, 1.25, 1.5, 2.0] {
            ctx.set_pixels_per_point(scale);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(920.0, 580.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    toolbar_button(ui, "Установить", Icon::Install, true);
                    sunken(ui, |ui| {
                        ui.label("Библиотека Steam");
                    });
                });
            });
            assert!(!output.shapes.is_empty(), "scale {scale}");
            output.textures_delta.clear();
        }
    }

    #[test]
    fn virtualized_table_at_two_window_sizes() {
        let ctx = egui::Context::default();
        apply(&ctx);
        for (width, height) in [(640.0, 480.0), (920.0, 620.0)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            };
            let mut rows = 0;
            let mut output = ctx.run_ui(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show_rows(
                        ui,
                        TABLE_ROW_HEIGHT,
                        5000,
                        |ui, range| {
                            rows += range.len();
                            for index in range {
                                let _ = ui.selectable_label(false, format!("Игра {index}"));
                            }
                        },
                    );
                });
            });
            assert!(
                rows > 0 && rows < 100,
                "{width}×{height}: rendered {rows} rows"
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn icons_have_opaque_pixels_at_both_sizes() {
        for icon in [
            Icon::Play,
            Icon::Install,
            Icon::Update,
            Icon::Remove,
            Icon::Properties,
            Icon::Settings,
        ] {
            for size in [16, 32] {
                assert!(
                    icon_image(icon, size)
                        .pixels
                        .iter()
                        .any(|pixel| pixel.a() == 255)
                );
            }
        }
    }
}

pub fn sunken<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let result = egui::Frame::new()
        .fill(WHITE)
        .stroke(Stroke::new(1.0, EDGE))
        .inner_margin(4.0)
        .show(ui, content);
    bevel(ui, result.response.rect, false);
    result.inner
}
