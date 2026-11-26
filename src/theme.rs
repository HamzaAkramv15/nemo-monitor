//! Design tokens (colour, type, spacing) and egui visuals.
//!
//! Direction: "Minimalism & Swiss" dashboard style - flat surfaces, thin borders,
//! one neo-grotesque typeface (SF Pro when present), high-contrast text (>= 4.5:1),
//! status never conveyed by colour alone (see widgets::status_chip).

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};

// Nemo palette: read from the desktop's own style files (~/.config/nemo/style.json), so the monitor follows the palette, the light/dark choice and the
// corner style the user picked. The names stay the ones the screens already use, as functions.
use std::sync::RwLock;

#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    sidebar: Color32,
    card: Color32,
    inset: Color32,
    raised: Color32,
    border: Color32,
    btn: Color32,
    btn_hover: Color32,
    btn_border: Color32,
    text: Color32,
    dim: Color32,
    faint: Color32,
    accent: Color32,
    good: Color32,
    warn: Color32,
    bad: Color32,
    info: Color32,
    violet: Color32,
    on_accent: Color32,
    light: bool,
    /// corner radius in points: 0 for square and notched corners, the theme's own for rounded
    radius: u8,
}

fn rgb(c: nemo_px::gfx::C) -> Color32 {
    Color32::from_rgb((c.0 >> 16) as u8, (c.0 >> 8) as u8, c.0 as u8)
}

/// Nemo palette → the monitor's roles; surfaces are made opaque, status colours stay distinct from the accent
fn palette_from(look: &nemo_px::look::Look) -> Palette {
    let t = &look.theme;
    let mix = |a: nemo_px::gfx::C, b: nemo_px::gfx::C, k: f32| rgb(a.alpha(1.0).lerp(b.alpha(1.0), k));
    Palette {
        bg: rgb(t.bg.alpha(1.0)),
        sidebar: rgb(t.panel.alpha(1.0)),
        card: rgb(t.surface.alpha(1.0)),
        inset: rgb(t.code_bg.alpha(1.0)),
        raised: rgb(t.surface_hi.alpha(1.0)),
        border: rgb(t.border.alpha(1.0)),
        btn: rgb(t.surface_hi.alpha(1.0)),
        btn_hover: mix(t.surface_hi, t.red, 0.25),
        btn_border: rgb(t.dim.alpha(1.0)),
        text: rgb(t.text.alpha(1.0)),
        dim: rgb(t.text_dim.alpha(1.0)),
        faint: rgb(t.text_faint.alpha(1.0)),
        accent: rgb(t.red.alpha(1.0)),
        good: rgb(t.ok.alpha(1.0)),
        warn: rgb(t.warn.alpha(1.0)),
        bad: if t.light { Color32::from_rgb(0xB4, 0x23, 0x18) } else { Color32::from_rgb(0xF8, 0x71, 0x71) },
        info: if t.light { Color32::from_rgb(0x0B, 0x6B, 0xA8) } else { Color32::from_rgb(0x38, 0xBD, 0xF8) },
        violet: rgb(t.red.alpha(1.0)),
        on_accent: rgb(t.on_accent.alpha(1.0)),
        light: t.light,
        radius: match nemo_px::style::current().corners {
            nemo_px::style::Corners::Round => nemo_px::style::current().radius.min(10),
            _ => 0,
        },
    }
}

static PAL: RwLock<Option<Palette>> = RwLock::new(None);

fn pal() -> Palette {
    if let Ok(g) = PAL.read() {
        if let Some(p) = *g {
            return p;
        }
    }
    reload();
    PAL.read().ok().and_then(|g| *g).expect("palette")
}

/// read the desktop's style files again (also when the palette changed while the monitor was open)
pub fn reload() {
    let look = nemo_px::look::Look::load("monitor");
    if let Ok(mut g) = PAL.write() {
        *g = Some(palette_from(&look));
    }
}

macro_rules! role {
    ($($name:ident => $field:ident),* $(,)?) => {
        $( #[inline] pub fn $name() -> Color32 { pal().$field } )*
    };
}
role!(c_bg => bg, c_sidebar => sidebar, c_card => card, c_inset => inset, c_raised => raised, c_border => border, c_btn => btn, c_btn_hover => btn_hover,
      c_btn_border => btn_border, c_text => text, c_dim => dim, c_faint => faint, c_accent => accent, c_good => good, c_warn => warn, c_bad => bad, c_info => info, c_violet => violet, c_on_accent => on_accent);
pub fn c_card2() -> Color32 {
    c_raised()
}
pub fn c_cyan() -> Color32 {
    c_info()
}
pub fn light() -> bool {
    pal().light
}
pub fn radius() -> u8 {
    pal().radius
}

// Spacing scale (4/8 rhythm)
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 24.0;

pub fn level_color(l: crate::level::Level) -> Color32 {
    match l {
        crate::level::Level::Beginner => c_good(),
        crate::level::Level::Intermediate => c_info(),
        crate::level::Level::Advanced => c_violet(),
    }
}

/// Green below `warn`, amber below `bad`, red above.
pub fn load_color(pct: f32, warn_at: f32, bad_at: f32) -> Color32 {
    if pct >= bad_at {
        c_bad()
    } else if pct >= warn_at {
        c_warn()
    } else {
        c_good()
    }
}

pub fn apply(ctx: &egui::Context) {
    reload();
    let light = light();
    ctx.options_mut(|o| o.theme_preference = if light { egui::ThemePreference::Light } else { egui::ThemePreference::Dark });
    ctx.set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });

    // Fonts of the Nemo desktop: Noto Sans for reading, Tiny5 (the pixel face) for headings; the system's own faces only as a fallback for scripts we do not ship
    let mut fonts = FontDefinitions::default();
    let mut add = |key: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(key.into(), std::sync::Arc::new(FontData::from_static(bytes)));
    };
    add("noto", include_bytes!("../assets/NotoSans-Regular.ttf"));
    add("noto-bold", include_bytes!("../assets/NotoSans-Bold.ttf"));
    add("tiny5", include_bytes!("../assets/Tiny5.ttf"));
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "noto".into());
    fonts.families.insert(FontFamily::Name("pixel".into()), vec!["tiny5".into(), "noto".into()]);
    fonts.families.insert(FontFamily::Name("bold".into()), vec!["noto-bold".into(), "noto".into()]);
    for (key, file) in [("arabic", "/usr/share/fonts/google-noto-vf/NotoSansArabic[wght].ttf"), ("symbols", "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf")] {
        if let Ok(bytes) = std::fs::read(file) {
            fonts.font_data.insert(key.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
            fonts.families.get_mut(&FontFamily::Proportional).unwrap().push(key.into());
            fonts.families.get_mut(&FontFamily::Monospace).unwrap().push(key.into());
        }
    }
    ctx.set_fonts(fonts);

    let mut v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    let r = radius();
    v.panel_fill = c_bg();
    v.window_fill = c_card();
    v.extreme_bg_color = c_inset();
    v.faint_bg_color = c_card();
    v.override_text_color = Some(c_text());
    v.window_stroke = Stroke::new(1.0_f32, c_border());
    v.window_corner_radius = CornerRadius::same(r);
    v.menu_corner_radius = CornerRadius::same(r);
    v.selection.bg_fill = c_accent().linear_multiply(0.30);
    v.selection.stroke = Stroke::new(1.0_f32, c_accent());
    v.hyperlink_color = c_accent();
    // flat pixel look: no soft shadows, hard 1-2 px edges
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow::NONE;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(r);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, c_border());
    v.widgets.inactive.bg_fill = c_btn();
    v.widgets.inactive.weak_bg_fill = c_btn();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, c_btn_border());
    v.widgets.hovered.bg_fill = c_btn_hover();
    v.widgets.hovered.weak_bg_fill = c_btn_hover();
    v.widgets.hovered.bg_stroke = Stroke::new(2.0_f32, c_accent());
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, c_text());
    v.widgets.active.bg_fill = c_accent().linear_multiply(0.5);
    v.widgets.active.weak_bg_fill = c_accent().linear_multiply(0.5);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(S3, S2);
        s.spacing.button_padding = egui::vec2(S4, 7.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::new(24.0, FontFamily::Name("pixel".into())));
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
    });
}
