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
    small: [egui::TextureHandle; 6],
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
        let small = std::array::from_fn(|index| {
            ctx.load_texture(
                format!("retro-{}-16", index),
                icon_image(kinds[index], 16),
                egui::TextureOptions::NEAREST,
            )
        });
        let large = std::array::from_fn(|index| {
            ctx.load_texture(
                format!("retro-{}-32", index),
                icon_image(kinds[index], 32),
                egui::TextureOptions::NEAREST,
            )
        });
        Self { small, large }
    }

    pub fn small(&self, icon: Icon) -> &egui::TextureHandle {
        &self.small[icon as usize]
    }
    pub fn large(&self, icon: Icon) -> &egui::TextureHandle {
        &self.large[icon as usize]
    }
}

pub fn toolbar_button(
    ui: &mut egui::Ui,
    label: &str,
    icon: &egui::TextureHandle,
    enabled: bool,
) -> egui::Response {
    let image = egui::Image::new((icon.id(), egui::vec2(16.0, 16.0)));
    let response = ui.add_enabled(enabled, egui::Button::image_and_text(image, label));
    bevel(ui, response.rect, !response.is_pointer_button_down_on());
    response
}

fn icon_image(icon: Icon, size: usize) -> egui::ColorImage {
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            if icon_pixel(icon, (x * 16 / size) as i32, (y * 16 / size) as i32) {
                let at = (y * size + x) * 4;
                rgba[at..at + 4].copy_from_slice(&[0, 0, 128, 255]);
            }
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([size, size], &rgba)
}

fn icon_pixel(icon: Icon, x: i32, y: i32) -> bool {
    match icon {
        Icon::Play => (3..=12).contains(&x) && (y - 7).abs() <= 12 - x,
        Icon::Install => {
            (x == 7 || x == 8) && (2..=9).contains(&y)
                || (6..=10).contains(&y) && (x - 7).abs() <= y - 6
                || y == 13 && (3..=12).contains(&x)
        }
        Icon::Update => {
            ((x - 7).pow(2) + (y - 7).pow(2) >= 20
                && (x - 7).pow(2) + (y - 7).pow(2) <= 42
                && x >= 2
                && y >= 2)
                || (x >= 9 && x <= 13 && y == 2)
                || (x == 13 && (2..=6).contains(&y))
        }
        Icon::Remove => {
            (2..=13).contains(&x)
                && (2..=13).contains(&y)
                && ((x - y).abs() <= 1 || (x + y - 15).abs() <= 1)
        }
        Icon::Properties => {
            (3..=12).contains(&x)
                && (2..=13).contains(&y)
                && (x == 3
                    || x == 12
                    || y == 2
                    || y == 13
                    || ((y == 6 || y == 9) && (5..=10).contains(&x)))
        }
        Icon::Settings => {
            (x - 7).abs() <= 3 && (y - 7).abs() <= 3 && ((x - 7).abs() == 3 || (y - 7).abs() == 3)
                || ((x == 7 || x == 8) && (1..=13).contains(&y))
                || ((y == 7 || y == 8) && (1..=13).contains(&x))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_renders_cyrillic_at_supported_dpi_scales() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let icons = Icons::new(&ctx);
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
                    toolbar_button(ui, "Установить", icons.small(Icon::Install), true);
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
