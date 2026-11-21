//! Design tokens (colour, type, spacing) and egui visuals.
//!
//! Direction: "Minimalism & Swiss" dashboard style - flat surfaces, thin borders,
//! one neo-grotesque typeface (SF Pro when present), high-contrast text (>= 4.5:1),
//! status never conveyed by colour alone (see widgets::status_chip).

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};

// Surfaces
pub const BG: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0B, 0x12, 0x22);
pub const CARD: Color32 = Color32::from_rgb(0x19, 0x21, 0x34);
pub const INSET: Color32 = Color32::from_rgb(0x12, 0x1A, 0x2D);
pub const RAISED: Color32 = Color32::from_rgb(0x23, 0x2D, 0x45);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x34, 0x4D);

// Buttons: clearly separated from the card surface they sit on
pub const BTN: Color32 = Color32::from_rgb(0x2C, 0x39, 0x58);
pub const BTN_HOVER: Color32 = Color32::from_rgb(0x38, 0x49, 0x72);
pub const BTN_BORDER: Color32 = Color32::from_rgb(0x52, 0x66, 0x92);

// Text
pub const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
pub const DIM: Color32 = Color32::from_rgb(0xA3, 0xB1, 0xC6); // >= 7:1 on BG
pub const FAINT: Color32 = Color32::from_rgb(0x84, 0x93, 0xAB); // >= 4.6:1 on CARD

// Semantic
pub const ACCENT: Color32 = Color32::from_rgb(0x60, 0xA5, 0xFA);
pub const GOOD: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
pub const WARN: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const BAD: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
pub const INFO: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
pub const VIOLET: Color32 = Color32::from_rgb(0xA7, 0x8B, 0xFA);

// Backwards-compatible aliases used across the UI
pub const CARD2: Color32 = RAISED;
pub const CYAN: Color32 = INFO;

// Spacing scale (4/8 rhythm)
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 24.0;

pub fn level_color(l: crate::level::Level) -> Color32 {
    match l {
        crate::level::Level::Beginner => GOOD,
        crate::level::Level::Intermediate => INFO,
        crate::level::Level::Advanced => VIOLET,
    }
}

/// Green below `warn`, amber below `bad`, red above.
pub fn load_color(pct: f32, warn: f32, bad: f32) -> Color32 {
    if pct >= bad {
        BAD
    } else if pct >= warn {
        WARN
    } else {
        GOOD
    }
}

fn load_font(fonts: &mut FontDefinitions, key: &str, paths: &[&str]) -> bool {
    for p in paths {
        if let Ok(bytes) = std::fs::read(p) {
            fonts.font_data.insert(key.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
            return true;
        }
    }
    false
}

pub fn apply(ctx: &egui::Context) {
    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    ctx.set_theme(egui::Theme::Dark);

    let mut fonts = FontDefinitions::default();
    // Primary UI face: SF Pro (neo-grotesque, Inter-like). Falls back to egui's bundled font.
    if load_font(&mut fonts, "ui", &["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/HelveticaNeue.ttc"]) {
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
    }
    // Monospace for numbers, paths and raw values.
    if load_font(&mut fonts, "mono", &["/System/Library/Fonts/SFNSMono.ttf", "/System/Library/Fonts/Menlo.ttc"]) {
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "mono".into());
    }
    // Symbol coverage (arrows, tick marks) as last resort.
    if load_font(
        &mut fonts,
        "symbols",
        &["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/Library/Fonts/Arial Unicode.ttf", "C:\\Windows\\Fonts\\seguisym.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"],
    ) {
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().push("symbols".into());
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().push("symbols".into());
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = INSET;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = ACCENT.linear_multiply(0.30);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.bg_fill = BTN;
    v.widgets.inactive.weak_bg_fill = BTN;
    v.widgets.inactive.bg_stroke = Stroke::new(1.25_f32, BTN_BORDER);
    v.widgets.hovered.bg_fill = BTN_HOVER;
    v.widgets.hovered.weak_bg_fill = BTN_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.active.bg_fill = ACCENT.linear_multiply(0.5);
    v.widgets.active.weak_bg_fill = ACCENT.linear_multiply(0.5);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(S3, S2);
        s.spacing.button_padding = egui::vec2(S4, 7.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(24.0));
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
    });
}
