use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;

use crate::settings::ThemeMode;

pub const BG: egui::Color32 = egui::Color32::from_rgb(0xF7, 0xF7, 0xF5);
pub const SURFACE: egui::Color32 = egui::Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const SURFACE_2: egui::Color32 = egui::Color32::from_rgb(0xF1, 0xF2, 0xF4);
pub const TEXT: egui::Color32 = egui::Color32::from_rgb(0x1F, 0x23, 0x28);
pub const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(0x6B, 0x72, 0x80);
pub const BORDER: egui::Color32 = egui::Color32::from_rgb(0xE5, 0xE7, 0xEB);
pub const PRIMARY: egui::Color32 = egui::Color32::from_rgb(0x25, 0x63, 0xEB);
pub const PRIMARY_HOVER: egui::Color32 = egui::Color32::from_rgb(0x1D, 0x4E, 0xD8);
pub const PRIMARY_SOFT: egui::Color32 = egui::Color32::from_rgb(0xDB, 0xEA, 0xFE);
pub const SUCCESS: egui::Color32 = egui::Color32::from_rgb(0x16, 0xA3, 0x4A);
pub const DANGER: egui::Color32 = egui::Color32::from_rgb(0xDC, 0x26, 0x26);

static DARK_MODE: AtomicBool = AtomicBool::new(false);

pub fn bg() -> egui::Color32 {
    if is_dark() { DARK_BG } else { BG }
}

pub fn surface() -> egui::Color32 {
    if is_dark() { DARK_SURFACE } else { SURFACE }
}

pub fn surface_2() -> egui::Color32 {
    if is_dark() { DARK_SURFACE_2 } else { SURFACE_2 }
}

pub fn text() -> egui::Color32 {
    if is_dark() { DARK_TEXT } else { TEXT }
}

pub fn text_muted() -> egui::Color32 {
    if is_dark() {
        DARK_TEXT_MUTED
    } else {
        TEXT_MUTED
    }
}

pub fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

const DARK_BG: egui::Color32 = egui::Color32::from_rgb(0x0F, 0x11, 0x15);
const DARK_SURFACE: egui::Color32 = egui::Color32::from_rgb(0x17, 0x1A, 0x20);
const DARK_SURFACE_2: egui::Color32 = egui::Color32::from_rgb(0x1F, 0x23, 0x2B);
const DARK_TEXT: egui::Color32 = egui::Color32::from_rgb(0xE8, 0xEA, 0xED);
const DARK_TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(0x9A, 0xA0, 0xA6);
const DARK_BORDER: egui::Color32 = egui::Color32::from_rgb(0x2A, 0x2F, 0x37);
const DARK_PRIMARY: egui::Color32 = egui::Color32::from_rgb(0x60, 0xA5, 0xFA);
const DARK_PRIMARY_HOVER: egui::Color32 = egui::Color32::from_rgb(0x93, 0xC5, 0xFD);
const DARK_PRIMARY_SOFT: egui::Color32 = egui::Color32::from_rgb(0x1E, 0x3A, 0x5F);

pub fn apply(ctx: &egui::Context, mode: ThemeMode) {
    DARK_MODE.store(mode == ThemeMode::Dark, Ordering::Relaxed);
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "pretendard".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Pretendard-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "pretendard-semibold".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Pretendard-SemiBold.ttf"
        ))),
    );

    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "pretendard".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "pretendard".to_owned());
    fonts.families.insert(
        egui::FontFamily::Name("semibold".into()),
        vec!["pretendard-semibold".to_owned(), "pretendard".to_owned()],
    );

    ctx.set_fonts(fonts);
    ctx.set_theme(match mode {
        ThemeMode::Light => egui::ThemePreference::Light,
        ThemeMode::Dark => egui::ThemePreference::Dark,
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match mode {
        ThemeMode::Light => egui::SystemTheme::Light,
        ThemeMode::Dark => egui::SystemTheme::Dark,
    }));
    ctx.set_visuals_of(egui::Theme::Light, visuals(false));
    ctx.set_visuals_of(egui::Theme::Dark, visuals(true));
    ctx.style_mut_of(egui::Theme::Light, configure_style);
    ctx.style_mut_of(egui::Theme::Dark, configure_style);
}

pub fn set_mode(ctx: &egui::Context, mode: ThemeMode) {
    DARK_MODE.store(mode == ThemeMode::Dark, Ordering::Relaxed);
    ctx.set_theme(match mode {
        ThemeMode::Light => egui::ThemePreference::Light,
        ThemeMode::Dark => egui::ThemePreference::Dark,
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match mode {
        ThemeMode::Light => egui::SystemTheme::Light,
        ThemeMode::Dark => egui::SystemTheme::Dark,
    }));
}

pub fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

pub fn regular(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Proportional)
}

pub fn strong(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text).font(semibold(size))
}

fn configure_style(style: &mut egui::Style) {
    style.spacing.item_spacing = egui::vec2(8.0, 4.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 28.0;
    style.text_styles = [
        (egui::TextStyle::Heading, semibold(18.0)),
        (egui::TextStyle::Body, regular(15.0)),
        (egui::TextStyle::Monospace, regular(13.0)),
        (egui::TextStyle::Button, regular(15.0)),
        (egui::TextStyle::Small, regular(13.0)),
    ]
    .into();
}

fn visuals(dark: bool) -> egui::Visuals {
    let (bg, surface, surface_2, text, muted, border, primary, primary_hover, primary_soft) =
        if dark {
            (
                DARK_BG,
                DARK_SURFACE,
                DARK_SURFACE_2,
                DARK_TEXT,
                DARK_TEXT_MUTED,
                DARK_BORDER,
                DARK_PRIMARY,
                DARK_PRIMARY_HOVER,
                DARK_PRIMARY_SOFT,
            )
        } else {
            (
                BG,
                SURFACE,
                SURFACE_2,
                TEXT,
                TEXT_MUTED,
                BORDER,
                PRIMARY,
                PRIMARY_HOVER,
                PRIMARY_SOFT,
            )
        };

    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.override_text_color = Some(text);
    visuals.panel_fill = bg;
    visuals.window_fill = surface;
    visuals.extreme_bg_color = surface_2;
    visuals.faint_bg_color = surface_2;
    visuals.window_stroke = egui::Stroke::new(1.0, border);
    visuals.selection.bg_fill = primary_soft;
    visuals.selection.stroke =
        egui::Stroke::new(3.0, egui::Color32::from_rgba_unmultiplied(37, 99, 235, 89));
    visuals.hyperlink_color = primary;
    visuals.error_fg_color = DANGER;

    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, muted);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(12);

    visuals.widgets.inactive.bg_fill = surface;
    visuals.widgets.inactive.weak_bg_fill = surface;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, text);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = primary_soft;
    visuals.widgets.hovered.weak_bg_fill = primary_soft;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, primary_hover);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, text);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.active.bg_fill = primary_soft;
    visuals.widgets.active.weak_bg_fill = primary_soft;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, primary);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, text);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.open.bg_fill = primary_soft;
    visuals.widgets.open.weak_bg_fill = primary_soft;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, primary);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(8);

    visuals
}
