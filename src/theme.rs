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
    shade: Color32,
    /// how opaque the big surfaces are (the style's glass, never below 0.86: text stays readable on any wallpaper)
    glass: f32,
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
        accent: readable(rgb(t.red.alpha(1.0)), rgb(t.bg.alpha(1.0)), rgb(t.text.alpha(1.0))),
        good: rgb(t.ok.alpha(1.0)),
        warn: rgb(t.warn.alpha(1.0)),
        bad: if t.light { Color32::from_rgb(0xB4, 0x23, 0x18) } else { Color32::from_rgb(0xF8, 0x71, 0x71) },
        info: readable(rgb(t.red.alpha(1.0)), rgb(t.bg.alpha(1.0)), rgb(t.text.alpha(1.0))),
        violet: readable(rgb(t.red.alpha(1.0)), rgb(t.bg.alpha(1.0)), rgb(t.text.alpha(1.0))),
        on_accent: rgb(t.on_accent.alpha(1.0)),
        shade: Color32::from_rgba_unmultiplied((t.shade.0 >> 16) as u8, (t.shade.0 >> 8) as u8, t.shade.0 as u8, (t.shade.0 >> 24) as u8),
        glass: t.glass.max(0.86).min(1.0),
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
    // NEMO_MONITOR_THEME=light|dark forces a theme (for testing); otherwise the desktop's own
    let forced = std::env::var("NEMO_MONITOR_THEME").ok().map(|t| t == "light");
    let look = nemo_px::look::Look::load_mode("monitor", forced);
    // the language of the desktop (NEMO_MONITOR_LANG overrides it, for testing)
    crate::i18n::set(&std::env::var("NEMO_MONITOR_LANG").unwrap_or_else(|_| look.lang.clone()));
    if let Ok(mut g) = PAL.write() {
        *g = Some(palette_from(&look));
    }
}

macro_rules! role {
    ($($name:ident => $field:ident),* $(,)?) => {
        $( #[inline] pub fn $name() -> Color32 { pal().$field } )*
    };
}
role!(c_card => card, c_inset => inset, c_raised => raised, c_border => border, c_btn => btn, c_btn_hover => btn_hover,
      c_btn_border => btn_border, c_text => text, c_dim => dim, c_faint => faint, c_accent => accent, c_good => good, c_warn => warn, c_bad => bad, c_info => info, c_violet => violet, c_on_accent => on_accent, c_shade => shade);
/// alternate and hovered rows of a table: a step away from the card colour in the direction of the text (lighter on dark, a touch darker on light), never a different surface
pub fn c_row_alt() -> Color32 {
    let (c, t) = (c_card(), c_text());
    mix_c(c, t, if light() { 0.05 } else { 0.045 })
}
pub fn c_row_hover() -> Color32 {
    mix_c(c_card(), c_accent(), if light() { 0.14 } else { 0.18 })
}
fn mix_c(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}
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
        // one accent, as everywhere on the desktop: the level is told by its name and its place, not by a colour of its own
        _ => c_accent(),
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
    v.extreme_bg_color = c_inset().gamma_multiply(0.6);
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
    v.widgets.inactive.bg_fill = c_btn().gamma_multiply(0.7);
    v.widgets.inactive.weak_bg_fill = c_btn().gamma_multiply(0.7);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, c_btn_border());
    v.widgets.hovered.bg_fill = c_btn_hover();
    v.widgets.hovered.weak_bg_fill = c_btn_hover();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, c_accent());
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, c_text());
    v.widgets.active.bg_fill = c_accent().linear_multiply(0.5);
    v.widgets.active.weak_bg_fill = c_accent().linear_multiply(0.5);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(S3, S2);
        s.spacing.button_padding = egui::vec2(S3 + 2.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::new(22.0, FontFamily::Name("pixel".into())));
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
    });
}

/// a rectangle with the corners cut off (the notched corner style of the desktop); `cut` is the size of the cut in points
pub fn notched(r: egui::Rect, cut: f32) -> Vec<egui::Pos2> {
    let c = cut.min(r.width() / 2.0).min(r.height() / 2.0);
    let p = egui::pos2;
    vec![p(r.left() + c, r.top()), p(r.right() - c, r.top()), p(r.right(), r.top() + c), p(r.right(), r.bottom() - c), p(r.right() - c, r.bottom()), p(r.left() + c, r.bottom()), p(r.left(), r.bottom() - c), p(r.left(), r.top() + c)]
}

/// a panel in the desktop's style: notched, one pixel border, a hard shadow below and to the right; round corners only when the theme says so
pub fn paint_panel(p: &egui::Painter, r: egui::Rect, fill: Color32, border: Color32, shadow: bool, cut: f32) {
    if radius() > 0 {
        if shadow {
            p.rect_filled(r.translate(egui::vec2(2.0, 2.0)), CornerRadius::same(radius()), c_shade());
        }
        p.rect_filled(r, CornerRadius::same(radius()), fill);
        p.rect_stroke(r, CornerRadius::same(radius()), Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
        return;
    }
    if shadow {
        p.add(egui::Shape::convex_polygon(notched(r.translate(egui::vec2(2.0, 2.0)), cut), c_shade(), Stroke::NONE));
    }
    p.add(egui::Shape::convex_polygon(notched(r.shrink(0.5), cut), fill, Stroke::new(1.0_f32, border)));
}

fn lum(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// the accent of the desktop, moved toward the text colour just far enough to be read on the background (a dark slate accent is fine for a button and too dim for a heading)
pub fn readable(accent: Color32, bg: Color32, text: Color32) -> Color32 {
    let mut c = accent;
    for k in 1..=10 {
        if contrast(c, bg) >= 4.5 {
            break;
        }
        c = accent.lerp_to_gamma(text, k as f32 / 10.0);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dark_accent_is_lifted_until_it_can_be_read() {
        let bg = Color32::from_rgb(0x10, 0x10, 0x14);
        let text = Color32::from_rgb(0xe8, 0xe8, 0xf0);
        let dark = Color32::from_rgb(0x51, 0x59, 0x7d);
        assert!(contrast(dark, bg) < 4.5);
        assert!(contrast(readable(dark, bg, text), bg) >= 4.5);
        let bright = Color32::from_rgb(0xb0, 0xa0, 0xff);
        assert_eq!(readable(bright, bg, text), bright, "an accent that reads already stays as it is");
    }
}

/// the window background and the side panels: the palette colour at the style's glass opacity, so the compositor's blur shows through
pub fn c_bg() -> Color32 {
    let p = pal();
    p.bg.gamma_multiply(p.glass)
}
pub fn c_sidebar() -> Color32 {
    let p = pal();
    p.sidebar.gamma_multiply(p.glass)
}
