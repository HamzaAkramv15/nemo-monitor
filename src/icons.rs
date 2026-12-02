//! Vector icons drawn with the painter (no emoji, no image assets).
//! One stroke weight and one outline style, per the design rules.

use eframe::egui::{vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub use nemo_monitor_core::icon::Icon;

/// the desktop's own 7x7 pixel icon for a screen's icon, when it has one (the others stay drawn as lines)
fn pixel_name(icon: Icon) -> Option<&'static str> {
    Some(match icon {
        Icon::Overview => "grid",
        Icon::Health => "check",
        Icon::Details => "gauge",
        Icon::Timeline => "clock",
        Icon::Investigate => "search",
        Icon::Hardware => "cpu",
        Icon::Settings => "gear",
        Icon::Processes => "menu",
        Icon::Performance | Icon::Diagnostics => "chart",
        Icon::Network => "net",
        Icon::Cpu => "cpu",
        Icon::Memory => "ram",
        Icon::System => "screen",
        Icon::History => "clock",
        Icon::Good => "check",
        _ => return None,
    })
}

fn pixel(p: &Painter, rect: Rect, name: &str, color: Color32) -> bool {
    let Some(rows) = nemo_px::gfx::icon7(name) else { return false };
    let cell = (rect.width().min(rect.height()) / 7.0).floor().max(2.0);
    let origin = Rect::from_center_size(rect.center(), vec2(cell * 7.0, cell * 7.0)).min;
    let origin = Pos2::new(origin.x.round(), origin.y.round());
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                p.rect_filled(Rect::from_min_size(origin + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell)), 0.0, color);
            }
        }
    }
    true
}

pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    if let Some(n) = pixel_name(icon) {
        if pixel(p, rect, n, color) {
            return;
        }
    }
    let w = rect.width();
    let h = rect.height();
    let pt = |x: f32, y: f32| -> Pos2 { rect.min + vec2(x * w, y * h) };
    let sw = (w / 12.0).clamp(1.3, 2.2);
    let st = Stroke::new(sw, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|(x, y)| pt(*x, *y)).collect(), st));
    };
    let circle = |cx: f32, cy: f32, r: f32| {
        p.circle_stroke(pt(cx, cy), r * w, st);
    };
    let dot = |cx: f32, cy: f32| {
        p.circle_filled(pt(cx, cy), sw * 0.8, color);
    };
    let rrect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), r * w, st, eframe::egui::StrokeKind::Inside);
    };
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| {
        let n = 24;
        let pts: Vec<Pos2> = (0..=n)
            .map(|k| {
                let a = (a0 + (a1 - a0) * k as f32 / n as f32).to_radians();
                pt(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, st));
    };
    match icon {
        Icon::Overview => {
            rrect(0.12, 0.12, 0.45, 0.45, 0.06);
            rrect(0.55, 0.12, 0.88, 0.45, 0.06);
            rrect(0.12, 0.55, 0.45, 0.88, 0.06);
            rrect(0.55, 0.55, 0.88, 0.88, 0.06);
        }
        // a heart-beat inside a shield-like box: the desktop's pulse
        Icon::Health => {
            rrect(0.1, 0.12, 0.9, 0.88, 0.14);
            line(&[(0.22, 0.52), (0.38, 0.52), (0.46, 0.3), (0.56, 0.72), (0.64, 0.52), (0.78, 0.52)]);
        }
        // these have the desktop's own pixel icon (pixel_name); the lines below are only the fallback when that icon is missing
        Icon::Details => line(&[(0.1, 0.8), (0.1, 0.2), (0.9, 0.2)]),
        Icon::Timeline => {
            circle(0.5, 0.5, 0.4);
            line(&[(0.5, 0.25), (0.5, 0.5), (0.7, 0.62)]);
        }
        Icon::Investigate => {
            circle(0.42, 0.42, 0.28);
            line(&[(0.62, 0.62), (0.9, 0.9)]);
        }
        Icon::Hardware => {
            rrect(0.25, 0.25, 0.75, 0.75, 0.06);
            for t in [0.38, 0.62] {
                line(&[(t, 0.1), (t, 0.25)]);
                line(&[(t, 0.75), (t, 0.9)]);
            }
        }
        Icon::Settings => {
            circle(0.5, 0.5, 0.18);
            circle(0.5, 0.5, 0.38);
        }
        Icon::Processes => {
            for y in [0.25, 0.5, 0.75] {
                line(&[(0.34, y), (0.9, y)]);
                dot(0.14, y);
            }
        }
        Icon::Performance => line(&[(0.08, 0.72), (0.3, 0.72), (0.42, 0.22), (0.58, 0.84), (0.7, 0.44), (0.92, 0.44)]),
        Icon::Startup => {
            arc(0.5, 0.56, 0.32, -55.0, 235.0);
            line(&[(0.5, 0.1), (0.5, 0.5)]);
        }
        Icon::Storage => {
            rrect(0.08, 0.3, 0.92, 0.72, 0.1);
            line(&[(0.2, 0.51), (0.5, 0.51)]);
            dot(0.76, 0.51);
        }
        Icon::Network => {
            arc(0.5, 0.82, 0.62, -135.0, -45.0);
            arc(0.5, 0.82, 0.42, -135.0, -45.0);
            arc(0.5, 0.82, 0.22, -135.0, -45.0);
            dot(0.5, 0.82);
        }
        Icon::Diagnostics => line(&[(0.06, 0.52), (0.28, 0.52), (0.4, 0.2), (0.56, 0.82), (0.67, 0.52), (0.94, 0.52)]),
        Icon::Good => {
            circle(0.5, 0.5, 0.4);
            line(&[(0.3, 0.52), (0.45, 0.67), (0.72, 0.36)]);
        }
        Icon::Note => {
            circle(0.5, 0.5, 0.4);
            dot(0.5, 0.3);
            line(&[(0.5, 0.45), (0.5, 0.72)]);
        }
        Icon::Warn => {
            line(&[(0.5, 0.1), (0.94, 0.86), (0.06, 0.86), (0.5, 0.1)]);
            line(&[(0.5, 0.4), (0.5, 0.6)]);
            dot(0.5, 0.73);
        }
        Icon::Bad => {
            circle(0.5, 0.5, 0.4);
            line(&[(0.34, 0.34), (0.66, 0.66)]);
            line(&[(0.66, 0.34), (0.34, 0.66)]);
        }
        Icon::Cpu => {
            rrect(0.26, 0.26, 0.74, 0.74, 0.05);
            for t in [0.4, 0.6] {
                line(&[(t, 0.1), (t, 0.26)]);
                line(&[(t, 0.74), (t, 0.9)]);
                line(&[(0.1, t), (0.26, t)]);
                line(&[(0.74, t), (0.9, t)]);
            }
        }
        Icon::Memory => {
            rrect(0.08, 0.28, 0.92, 0.66, 0.05);
            for x in [0.22, 0.4, 0.58, 0.76] {
                line(&[(x, 0.66), (x, 0.8)]);
            }
            line(&[(0.2, 0.47), (0.8, 0.47)]);
        }
        Icon::Battery => {
            rrect(0.08, 0.28, 0.82, 0.72, 0.06);
            line(&[(0.9, 0.42), (0.9, 0.58)]);
            line(&[(0.2, 0.5), (0.52, 0.5)]);
        }
        Icon::Cleanup => {
            line(&[(0.18, 0.28), (0.82, 0.28)]);
            line(&[(0.38, 0.28), (0.38, 0.16), (0.62, 0.16), (0.62, 0.28)]);
            line(&[(0.26, 0.28), (0.32, 0.86), (0.68, 0.86), (0.74, 0.28)]);
            line(&[(0.44, 0.44), (0.45, 0.72)]);
            line(&[(0.56, 0.44), (0.55, 0.72)]);
        }
        Icon::History => {
            circle(0.5, 0.5, 0.4);
            line(&[(0.5, 0.26), (0.5, 0.5), (0.68, 0.6)]);
        }
        Icon::System => {
            rrect(0.1, 0.16, 0.9, 0.66, 0.06);
            line(&[(0.34, 0.86), (0.66, 0.86)]);
            line(&[(0.5, 0.66), (0.5, 0.86)]);
        }
    }
}

pub fn square(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    paint(p, Rect::from_center_size(center, vec2(size, size)), icon, color);
}
