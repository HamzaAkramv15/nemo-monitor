//! Reusable painted widgets: cards, chips, bars, gauges, charts, stat rows.

use std::collections::VecDeque;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui,
};

use crate::diagnostics::Sev;
use crate::icons::{self, Icon};
use crate::level::Level;
use crate::state::{stats, Stats};
use crate::theme::*;

// ---------------------------------------------------------------- containers

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let slot = ui.painter().add(Shape::Noop);
    let out = Frame::new()
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 2.0);
            // ui.columns() hands out *justified* layouts, which stretch every button
            // to full width. Reset to a plain top-down layout inside cards.
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), add).inner
        });
    let r = out.response.rect;
    let rr = Rect::from_min_size(r.min, r.size() - vec2(2.0, 2.0));
    let mut sh = Vec::new();
    if radius() > 0 {
        sh.push(Shape::rect_filled(rr, CornerRadius::same(radius()), c_card().gamma_multiply(0.62)));
        sh.push(Shape::rect_stroke(rr, CornerRadius::same(radius()), Stroke::new(1.0_f32, c_border()), StrokeKind::Inside));
    } else {
        // flat like the lists of the other apps: a translucent plate (the blur shows through) and a thin edge, no shadow
        sh.push(Shape::convex_polygon(notched(rr.shrink(0.5), 2.0), c_card().gamma_multiply(0.62), Stroke::new(1.0_f32, c_border().gamma_multiply(0.8))));
    }
    ui.painter().set(slot, Shape::Vec(sh));
    out.inner
}

/// Recessed panel inside a card (chart wells, code blocks).
pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let slot = ui.painter().add(Shape::Noop);
    let out = Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), add).inner
    });
    let r = out.response.rect;
    let shape = if radius() > 0 {
        Shape::rect_filled(r, CornerRadius::same(radius()), c_inset())
    } else {
        Shape::convex_polygon(notched(r.shrink(0.5), 2.0), c_inset(), Stroke::new(1.0_f32, c_border()))
    };
    ui.painter().set(slot, shape);
    out.inner
}

/// Section header with icon, used at the top of cards.
pub fn section(ui: &mut Ui, icon: Icon, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = S2;
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        icons::paint(ui.painter(), r, icon, c_accent());
        ui.label(RichText::new(crate::i18n::tr(text)).size(14.0).color(c_text()));
    });
    ui.add_space(S1);
}

pub fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(crate::i18n::tr(text)).size(14.0));
}

pub fn small_caps(ui: &mut Ui, text: &str) {
    term_label(ui, RichText::new(crate::i18n::tr(text).to_lowercase()).size(12.0).color(c_dim()), text);
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) {
    let t: String = text.into();
    ui.label(RichText::new(crate::i18n::tr(&t)).color(c_dim()));
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace().size(12.5)
}

// ---------------------------------------------------------------- chips

pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(crate::i18n::tr(text).to_string(), FontId::proportional(12.0), color);
    let size = galley.size() + vec2(16.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(radius().min(3)), color.linear_multiply(0.14));
    ui.painter().rect_stroke(rect, CornerRadius::same(radius().min(3)), Stroke::new(1.0_f32, color.linear_multiply(0.6)), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

pub fn sev_color(s: Sev) -> Color32 {
    match s {
        Sev::Good => c_good(),
        Sev::Note => c_info(),
        Sev::Warn => c_warn(),
        Sev::Bad => c_bad(),
    }
}

pub fn sev_icon(s: Sev) -> Icon {
    match s {
        Sev::Good => Icon::Good,
        Sev::Note => Icon::Note,
        Sev::Warn => Icon::Warn,
        Sev::Bad => Icon::Bad,
    }
}

/// Status = shape + word + colour, never colour alone.
pub fn status_chip(ui: &mut Ui, s: Sev, text: &str) {
    let c = sev_color(s);
    let galley = ui.painter().layout_no_wrap(crate::i18n::tr(text).to_string(), FontId::proportional(12.0), c);
    let size = vec2(galley.size().x + 34.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(radius().min(3)), c.linear_multiply(0.14));
    ui.painter().rect_stroke(rect, CornerRadius::same(radius().min(3)), Stroke::new(1.0_f32, c.linear_multiply(0.6)), StrokeKind::Inside);
    icons::square(ui.painter(), pos2(rect.left() + 14.0, rect.center().y), 14.0, sev_icon(s), c);
    ui.painter().galley(pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, c);
}

/// Bare status icon (for dense tables and lists).
pub fn status_icon(ui: &mut Ui, s: Sev, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    icons::paint(ui.painter(), r, sev_icon(s), sev_color(s));
}

// ---------------------------------------------------------------- text blocks

pub fn explain(ui: &mut Ui, level: Level, b: &str, i: &str, a: &str) {
    ui.add(egui::Label::new(RichText::new(crate::i18n::tr(level.pick(b, i, a))).color(c_text())).wrap());
}

/// Compact "what is this?" banner tinted by the active level. Open by default for beginners,
/// collapsed for experts (who want the data first).
/// the explanations a person has already seen (one file, shared by every run): a banner opens by itself the first time and stays folded afterwards
fn seen_set() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static SEEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    SEEN.get_or_init(|| {
        let p = nemo_monitor_core::prefs::path().with_file_name("seen.txt");
        std::sync::Mutex::new(std::fs::read_to_string(p).map(|t| t.lines().map(|l| l.to_string()).collect()).unwrap_or_default())
    })
}

fn mark_seen(key: &str) {
    if let Ok(mut s) = seen_set().lock() {
        if s.insert(key.to_string()) {
            let p = nemo_monitor_core::prefs::path().with_file_name("seen.txt");
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let mut v: Vec<&String> = s.iter().collect();
            v.sort();
            let _ = std::fs::write(p, v.iter().map(|x| x.as_str()).collect::<Vec<_>>().join("\n"));
        }
    }
}

pub fn about(ui: &mut Ui, level: Level, heading: &str, b: &str, i: &str, a: &str) {
    let c = level_color(level);
    let id = ui.make_persistent_id(("about", heading, level as u8));
    let first_time = !seen_set().lock().map(|s| s.contains(heading)).unwrap_or(true);
    let slot = ui.painter().add(Shape::Noop);
    let out = Frame::new()
        .inner_margin(Margin { left: 14, right: 10, top: 6, bottom: 6 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, level == Level::Beginner && first_time);
            state
                .show_header(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::tr(heading).to_lowercase()).color(c));
                })
                .body(|ui| {
                    ui.add_space(S1);
                    explain(ui, level, b, i, a);
                });
        });
    mark_seen(heading);
    let r = out.response.rect;
    ui.painter().set(slot, Shape::Vec(vec![Shape::rect_filled(r, CornerRadius::ZERO, c.gamma_multiply(0.07)), Shape::rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), CornerRadius::ZERO, c)]));
}

// ---------------------------------------------------------------- bars

pub fn bar(ui: &mut Ui, frac: f32, color: Color32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    // blocks, like the bars of the desktop's own panels
    let block = (height * 0.8).clamp(5.0, 8.0);
    let step = block + 2.0;
    let n = ((rect.width() + 2.0) / step).floor().max(1.0) as usize;
    let on = (frac.clamp(0.0, 1.0) * n as f32).round() as usize;
    let used = n as f32 * step - 2.0;
    let x0 = rect.left() + (rect.width() - used) / 2.0;
    for k in 0..n {
        let r = Rect::from_min_size(pos2(x0 + k as f32 * step, rect.center().y - height / 2.0 + (height - height.min(block * 1.6)) / 2.0), vec2(block, height.min(block * 1.6)));
        ui.painter().rect_filled(r, CornerRadius::ZERO, if k < on { color } else { c_raised() });
    }
}

/// Bar with tick marks at warning/critical thresholds (all fractions of full scale).
pub fn threshold_bar(ui: &mut Ui, value: f32, warn: f32, bad: f32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height + 8.0), Sense::hover());
    let track = Rect::from_min_size(rect.min + vec2(0.0, 4.0), vec2(rect.width(), height));
    ui.painter().rect_filled(track, CornerRadius::same(99), c_raised());
    let col = if value >= bad { c_bad() } else if value >= warn { c_warn() } else { c_good() };
    let f = value.clamp(0.0, 1.0);
    ui.painter().rect_filled(Rect::from_min_size(track.min, vec2((track.width() * f).max(height), height)), CornerRadius::same(99), col);
    for (t, c) in [(warn, c_warn()), (bad, c_bad())] {
        let x = track.left() + track.width() * t.clamp(0.0, 1.0);
        ui.painter().line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.5_f32, c));
    }
}

pub fn stacked_bar(ui: &mut Ui, segs: &[(f32, Color32)], height: f32) -> Rect {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), c_raised());
    let mut x = rect.left();
    for (f, c) in segs {
        let sw = rect.width() * f.clamp(0.0, 1.0);
        if sw > 0.5 {
            ui.painter().rect_filled(Rect::from_min_size(pos2(x, rect.top()), vec2(sw, height)), CornerRadius::ZERO, *c);
            x += sw;
        }
    }
    ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, c_border()), StrokeKind::Inside);
    rect
}

pub fn legend_dot(ui: &mut Ui, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(3), color);
        ui.label(RichText::new(crate::i18n::tr(text)).size(12.0).color(c_dim()));
    });
}

/// Row of per-core cells; colour intensity = utilisation, number inside.
pub fn heat_strip(ui: &mut Ui, values: &[f32]) {
    let n = values.len().max(1);
    let gap = 4.0;
    let w = ui.available_width();
    let cell = ((w - gap * (n as f32 - 1.0)) / n as f32).clamp(28.0, 64.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (i, v) in values.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(cell, 44.0), Sense::hover());
            let c = load_color(*v, 60.0, 85.0);
            let t = (*v / 100.0).clamp(0.0, 1.0);
            ui.painter().rect_filled(r, CornerRadius::same(6), c_inset());
            let fill = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * t), r.max);
            ui.painter().rect_filled(fill, CornerRadius::same(6), c.linear_multiply(0.55));
            ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0_f32, c_border()), StrokeKind::Inside);
            ui.painter().text(r.center() - vec2(0.0, 6.0), Align2::CENTER_CENTER, format!("{:.0}", v), FontId::monospace(13.0), c_text());
            ui.painter().text(r.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, format!("c{}", i), FontId::proportional(10.0), c_dim());
            resp.on_hover_text(format!("Core {}: {:.1}% busy", i, v));
        }
    });
}

// ---------------------------------------------------------------- gauges & charts

pub fn gauge(ui: &mut Ui, frac: f32, color: Color32, centre: &str, sub: &str, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let c = rect.center();
    let _r = size * 0.42;
        let start = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    // a segmented ring of smooth, anti-aliased sectors: the same cells as the other Nemo gauges (equal segments, equal gaps), but crisp at any size and scale.
    // Filled cells get a lighter edge on the outside so the band has a little depth; the unfilled ones are a quiet track.
    let f = frac.clamp(0.0, 1.0);
    let n = 20usize;
    let on = (f * n as f32).round() as usize;
    let thick = (size * 0.11).max(5.0);
    let r_out = size * 0.47;
    let r_in = r_out - thick;
    let gap = 0.045_f32; // radians between cells
    let step = sweep / n as f32;
    let arc = |ui: &Ui, a0: f32, a1: f32, fill: Color32, edge: Option<Color32>| {
        let seg = 6;
        let mut pts: Vec<egui::Pos2> = Vec::with_capacity(seg * 2 + 2);
        for k in 0..=seg {
            let a = a0 + (a1 - a0) * k as f32 / seg as f32;
            pts.push(pos2(c.x + r_out * a.cos(), c.y + r_out * a.sin()));
        }
        for k in (0..=seg).rev() {
            let a = a0 + (a1 - a0) * k as f32 / seg as f32;
            pts.push(pos2(c.x + r_in * a.cos(), c.y + r_in * a.sin()));
        }
        ui.painter().add(egui::Shape::convex_polygon(pts, fill, egui::Stroke::NONE));
        if let Some(e) = edge {
            let outer: Vec<egui::Pos2> = (0..=seg).map(|k| { let a = a0 + (a1 - a0) * k as f32 / seg as f32; pos2(c.x + (r_out - 0.75) * a.cos(), c.y + (r_out - 0.75) * a.sin()) }).collect();
            ui.painter().add(egui::Shape::line(outer, egui::Stroke::new(1.5_f32, e)));
        }
    };
    for k in 0..n {
        let a0 = start + step * k as f32 + gap / 2.0;
        let a1 = start + step * (k + 1) as f32 - gap / 2.0;
        if k < on {
            arc(ui, a0, a1, color, None);
        } else {
            arc(ui, a0, a1, c_raised(), None);
        }
    }
    let centre = crate::i18n::tr(centre);
    let sub = crate::i18n::tr(sub);
    // the word must sit inside the ring: shrink it until its measured width fits the inner circle
    let room = (r_in - 3.0) * 2.0 * 0.92;
    let mut fs = size * 0.22;
    let width = |fs: f32| ui.painter().layout_no_wrap(centre.to_string(), FontId::proportional(fs), c_text()).size().x;
    while fs > 9.0 && width(fs) > room {
        fs -= 0.5;
    }
    ui.painter().text(c - vec2(0.0, size * 0.04), Align2::CENTER_CENTER, centre, FontId::proportional(fs), c_text());
    let mut sf = size * 0.105;
    while sf > 8.0 && ui.painter().layout_no_wrap(sub.to_string(), FontId::proportional(sf), c_dim()).size().x > room * 0.9 {
        sf -= 0.5;
    }
    ui.painter().text(c + vec2(0.0, size * 0.15), Align2::CENTER_CENTER, sub, FontId::proportional(sf), c_dim());
}

pub fn sparkline(ui: &mut Ui, data: &VecDeque<f32>, color: Color32, max: f32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let n = 90usize;
    let start = data.len().saturating_sub(n);
    let pts: Vec<f32> = data.iter().skip(start).cloned().collect();
    if pts.len() < 2 {
        return;
    }
    let m = max.max(0.0001);
    let xs = |i: usize| rect.left() + rect.width() * (n - pts.len() + i) as f32 / (n - 1) as f32;
    let ys = |v: f32| rect.bottom() - 2.0 - (rect.height() - 4.0) * (v / m).clamp(0.0, 1.0);
    let line: Vec<egui::Pos2> = pts.iter().enumerate().map(|(i, v)| pos2(xs(i), ys(*v))).collect();
    for k in 0..line.len() - 1 {
        let q = vec![line[k], line[k + 1], pos2(line[k + 1].x, rect.bottom()), pos2(line[k].x, rect.bottom())];
        ui.painter().add(Shape::convex_polygon(q, color.linear_multiply(0.16), Stroke::NONE));
    }
    ui.painter().add(Shape::line(line, Stroke::new(1.6_f32, color)));
}

pub struct Series<'a> {
    pub data: &'a VecDeque<f32>,
    pub color: Color32,
    pub name: &'a str,
}

pub fn line_chart(ui: &mut Ui, series: &[Series], max: f32, height: f32, window: usize, fmt: &dyn Fn(f32) -> String) {
    line_chart_t(ui, series, max, height, window, fmt, 1.0);
}

/// Like `line_chart`, with `secs` seconds between points (history charts use 60).
pub fn line_chart_t(ui: &mut Ui, series: &[Series], max: f32, height: f32, window: usize, fmt: &dyn Fn(f32) -> String, secs: f32) {
    let longest = series.iter().map(|s| s.data.len()).max().unwrap_or(0);
    let window = window.min(longest.max(30)).max(10);
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(8), c_inset());
    p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, c_border()), StrokeKind::Inside);
    let plot = Rect::from_min_max(rect.min + vec2(80.0, 10.0), rect.max - vec2(12.0, 22.0));
    for k in 0..=4 {
        let f = k as f32 / 4.0;
        let y = plot.bottom() - plot.height() * f;
        p.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0_f32, c_border().linear_multiply(0.7)));
        p.text(pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, fmt(max * f), FontId::monospace(10.5), c_dim());
    }
    p.text(pos2(plot.left(), plot.bottom() + 5.0), Align2::LEFT_TOP, format!("{} ago", crate::level::duration((window as f32 * secs) as u64)), FontId::proportional(11.0), c_dim());
    p.text(pos2(plot.right(), plot.bottom() + 5.0), Align2::RIGHT_TOP, "now", FontId::proportional(11.0), c_dim());
    let m = max.max(0.0001);
    let xs = |len: usize, i: usize| plot.left() + plot.width() * (window - len + i) as f32 / (window - 1) as f32;
    let ys = |v: f32| plot.bottom() - plot.height() * (v / m).clamp(0.0, 1.0);
    for (si, s) in series.iter().enumerate() {
        let start = s.data.len().saturating_sub(window);
        let pts: Vec<f32> = s.data.iter().skip(start).cloned().collect();
        if pts.len() < 2 {
            continue;
        }
        let line: Vec<egui::Pos2> = pts.iter().enumerate().map(|(i, v)| pos2(xs(pts.len(), i), ys(*v))).collect();
        if si == 0 {
            for k in 0..line.len() - 1 {
                let q = vec![line[k], line[k + 1], pos2(line[k + 1].x, plot.bottom()), pos2(line[k].x, plot.bottom())];
                p.add(Shape::convex_polygon(q, s.color.linear_multiply(0.15), Stroke::NONE));
            }
        }
        p.add(Shape::line(line, Stroke::new(1.8_f32, s.color)));
    }
    if let Some(h) = resp.hover_pos() {
        if plot.contains(h) {
            let len = series.first().map(|s| s.data.len().min(window)).unwrap_or(0);
            if len > 1 {
                let frac = (h.x - plot.left()) / plot.width();
                let back = ((1.0 - frac) * (window - 1) as f32).round() as usize;
                if back < len {
                    let x = plot.right() - plot.width() * back as f32 / (window - 1) as f32;
                    p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0_f32, c_dim()));
                    let mut text = format!("{} ago", crate::level::duration((back as f32 * secs) as u64));
                    for s in series {
                        let i = s.data.len() - 1 - back.min(s.data.len() - 1);
                        text.push_str(&format!("\n{}: {}", s.name, fmt(s.data[i])));
                    }
                    let galley = p.layout(text, FontId::proportional(12.0), c_text(), 240.0);
                    let sz = galley.size() + vec2(14.0, 10.0);
                    let mut tl = pos2(x + 10.0, plot.top() + 6.0);
                    if tl.x + sz.x > rect.right() {
                        tl.x = x - 10.0 - sz.x;
                    }
                    p.rect_filled(Rect::from_min_size(tl, sz), CornerRadius::same(6), c_raised());
                    p.rect_stroke(Rect::from_min_size(tl, sz), CornerRadius::same(6), Stroke::new(1.0_f32, c_border()), StrokeKind::Inside);
                    p.galley(tl + vec2(7.0, 5.0), galley, c_text());
                }
            }
        }
    }
    ui.horizontal(|ui| {
        for s in series {
            legend_dot(ui, s.color, s.name);
        }
    });
}

/// "min avg max p95" read-out for a series over `window` samples.
pub fn stats_row(ui: &mut Ui, data: &VecDeque<f32>, window: usize, fmt: &dyn Fn(f32) -> String) -> Stats {
    let s = stats(data, window);
    ui.horizontal_wrapped(|ui| {
        for (k, v) in [("min", s.min), ("avg", s.mean), ("p95", s.p95), ("max", s.max), ("now", s.last)] {
            ui.label(RichText::new(k).size(11.5).color(c_dim()));
            ui.label(mono(fmt(v)).strong());
            ui.add_space(S2);
        }
    });
    s
}

// ---------------------------------------------------------------- controls & numbers

/// Segmented chip row; returns the new index if changed.
/// the ring that shows where the keyboard is: custom-painted controls (rows, sidebar entries) draw it themselves, the standard buttons already do
pub fn focus_ring(ui: &Ui, resp: &egui::Response, rect: Rect) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(4), Stroke::new(2.0_f32, c_accent()), egui::StrokeKind::Inside);
    }
}

pub fn chips(ui: &mut Ui, labels: &[&str], current: usize, color: Color32) -> Option<usize> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, l) in labels.iter().enumerate() {
            let on = i == current;
            let text = RichText::new(crate::i18n::tr(l).to_lowercase()).color(c_text());
            let b = egui::Button::new(text)
                .fill(if on { color.gamma_multiply(0.35) } else { c_raised().gamma_multiply(0.6) })
                .stroke(Stroke::new(1.0_f32, if on { color } else { c_border() }))
                .corner_radius(CornerRadius::same(radius().min(3)));
            let r = ui.add(b);
            // a screen reader hears which of the choices is the current one
            let spoken = crate::i18n::tr(l).to_string();
            r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, spoken.clone()));
            crate::drive::reg(l, r.rect);
            if r.clicked() {
                out = Some(i);
            }
        }
    });
    out
}

pub fn stat(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    // in a wrapping row a block that does not fit goes to the next line whole, instead of being squeezed to one letter per line
    let need = ui.painter().layout_no_wrap(value.to_string(), FontId::proportional(20.0), color).size().x.max(ui.painter().layout_no_wrap(crate::i18n::tr(label).to_lowercase(), FontId::proportional(12.0), color).size().x) + 4.0;
    if ui.layout().is_horizontal() && ui.available_width() < need {
        ui.end_row();
    }
    ui.vertical(|ui| {
        ui.set_min_width(need);
        ui.spacing_mut().item_spacing.y = 2.0;
        term_label(ui, RichText::new(crate::i18n::tr(label).to_lowercase()).size(12.0).color(c_dim()), label);
        ui.label(RichText::new(value).size(20.0).color(color).strong());
    });
}

pub fn kv(ui: &mut Ui, k: &str, v: &str) {
    ui.horizontal_wrapped(|ui| {
        term_label(ui, RichText::new(crate::i18n::tr(k)).color(c_dim()), k);
        ui.label(RichText::new(v).strong());
    });
}

pub fn kv_help(ui: &mut Ui, k: &str, v: &str, help: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::i18n::tr(k)).color(c_dim())).on_hover_text(crate::i18n::tr(help));
        ui.label(RichText::new(v).strong()).on_hover_text(crate::i18n::tr(help));
    });
}

/// Aligned two-column key/value block.
pub fn kv_grid(ui: &mut Ui, id: &str, rows: &[(&str, String)]) {
    egui::Grid::new(id).num_columns(2).spacing([S4, 4.0]).show(ui, |ui| {
        for (k, v) in rows {
            term_label(ui, RichText::new(*k).color(c_dim()), k);
            ui.label(mono(v.clone()));
            ui.end_row();
        }
    });
}

// ---------------------------------------------------------------- buttons

/// Standard button: clearly visible fill and border, comfortable hit area.
pub fn btn(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    let t: String = text.into();
    let r = ui.add(egui::Button::new(RichText::new(crate::i18n::tr(&t)).size(13.5)).min_size(vec2(0.0, 32.0)));
    crate::drive::reg(&t, r.rect);
    r
}

/// Compact button for dense rows (still a 28 px target).
pub fn small_btn(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    let t: String = text.into();
    let r = ui.add(egui::Button::new(RichText::new(crate::i18n::tr(&t)).size(12.5)).min_size(vec2(0.0, 28.0)));
    crate::drive::reg(&t, r.rect);
    r
}

/// The one main action on a screen.
pub fn primary(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    let t: String = text.into();
    let r = ui.add(
        egui::Button::new(RichText::new(crate::i18n::tr(&t)).size(14.0).strong().color(c_on_accent()))
            .fill(c_accent())
            .stroke(Stroke::new(1.5_f32, c_text()))
            .min_size(vec2(0.0, 36.0)),
    );
    crate::drive::reg(&t, r.rect);
    r
}

/// Destructive action.
pub fn danger(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    let t: String = text.into();
    let r = ui.add(
        egui::Button::new(RichText::new(crate::i18n::tr(&t)).size(13.5).strong().color(c_text()))
            .fill(c_bad().linear_multiply(0.55))
            .stroke(Stroke::new(1.5_f32, c_bad()))
            .min_size(vec2(0.0, 32.0)),
    );
    crate::drive::reg(&t, r.rect);
    r
}

/// Two-state toggle that looks like a button.
pub fn toggle(ui: &mut Ui, text: &str, on: bool) -> egui::Response {
    let (fill, stroke, col) = if on {
        (c_accent().linear_multiply(0.30), c_accent(), c_text())
    } else {
        (c_btn(), c_btn_border(), c_dim())
    };
    let r = ui.add(egui::Button::new(RichText::new(crate::i18n::tr(text)).size(13.0).color(col)).fill(fill).stroke(Stroke::new(1.5_f32, stroke)).min_size(vec2(0.0, 30.0)));
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, crate::i18n::tr(text).to_string()));
    crate::drive::reg(text, r.rect);
    r
}

// ---------------------------------------------------------------- glossary links

/// A label that opens the glossary when it matches a known term; plain label otherwise.
pub fn term_label(ui: &mut Ui, text: RichText, key: &str) -> egui::Response {
    match crate::glossary::find(key) {
        Some(t) => {
            let resp = ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                let r = resp.rect;
                ui.painter().line_segment([pos2(r.left(), r.bottom() - 1.0), pos2(r.right(), r.bottom() - 1.0)], Stroke::new(1.0_f32, c_accent()));
            }
            if resp.clicked() {
                crate::glossary::open(ui.ctx(), t.title);
            }
            resp.on_hover_text(crate::i18n::tr("Click to learn what this means"))
        }
        None => ui.label(text),
    }
}

/// A list and its detail pane: side by side when there is room for both, otherwise one above the other, with the page's height shared between them so that the
/// selected thing is always on screen next to the list (the detail has its own scroll). `has_detail`: something is selected.
pub fn split(ui: &mut Ui, min_list: f32, min_detail: f32, has_detail: bool, list: impl FnOnce(&mut Ui, f32, f32), detail: impl FnOnce(&mut Ui, f32)) {
    let avail = ui.available_size();
    let page_h = avail.y.min(ui.ctx().screen_rect().height()).max(320.0);
    if avail.x >= min_list + min_detail + 12.0 {
        let dw = (avail.x * 0.42).clamp(min_detail, 400.0);
        let tw = avail.x - dw - 12.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(tw, page_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_width(tw);
                list(ui, tw, page_h);
            });
            ui.allocate_ui_with_layout(vec2(dw, page_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_width(dw);
                egui::ScrollArea::vertical().id_salt("split_detail").auto_shrink([false, false]).show(ui, |ui| detail(ui, dw));
            });
        });
    } else {
        let w = avail.x;
        let list_h = if has_detail { (page_h * 0.44).max(210.0) } else { page_h };
        ui.allocate_ui_with_layout(vec2(w, list_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            list(ui, w, list_h);
        });
        if has_detail {
            ui.add_space(S2);
            egui::ScrollArea::vertical().id_salt("split_detail_stacked").auto_shrink([false, false]).max_height((page_h - list_h - S2).max(160.0)).show(ui, |ui| detail(ui, w));
        } else {
            detail(ui, w);
        }
    }
}

/// What `columns` hands to its closure: side-by-side columns when the page is wide, and a stack when it is not. Either way the closure writes `cols[0]`, `cols[1]`
/// in order; in a stack, the next one is created below the one before it the moment it is first used.
pub enum Cols<'a> {
    Wide(&'a mut [Ui]),
    Stack { uis: Vec<Ui>, left: f32, width: f32, parent_clip: Rect, n: usize },
}

impl std::ops::Index<usize> for Cols<'_> {
    type Output = Ui;
    fn index(&self, i: usize) -> &Ui {
        match self {
            Cols::Wide(v) => &v[i],
            Cols::Stack { uis, .. } => &uis[i],
        }
    }
}

impl std::ops::IndexMut<usize> for Cols<'_> {
    fn index_mut(&mut self, i: usize) -> &mut Ui {
        match self {
            Cols::Wide(v) => &mut v[i],
            Cols::Stack { uis, left, width, parent_clip, n } => {
                assert!(i < *n, "column {i} of {n}");
                while uis.len() <= i {
                    // below the previous one (they are used in order), a gap between
                    let top = uis.last().map(|u| u.min_rect().bottom() + S2).unwrap_or(parent_clip.top());
                    let r = Rect::from_min_size(pos2(*left, top), vec2(*width, 100_000.0));
                    let parent = uis.first_mut().expect("the first column is made before the others");
                    let child = parent.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::LEFT)));
                    uis.push(child);
                }
                &mut uis[i]
            }
        }
    }
}

/// `ui.columns(n, …)` that does not squeeze: with less than `min_each` points per column the columns are stacked instead
pub fn columns_min<R>(ui: &mut Ui, n: usize, min_each: f32, f: impl FnOnce(&mut Cols) -> R) -> R {
    if ui.available_width() >= n as f32 * min_each {
        return ui.columns(n, |cols| f(&mut Cols::Wide(cols)));
    }
    let width = ui.available_width();
    let r0 = Rect::from_min_size(ui.cursor().min, vec2(width, 100_000.0));
    let first = ui.new_child(egui::UiBuilder::new().max_rect(r0).layout(egui::Layout::top_down(egui::Align::LEFT)));
    let mut cols = Cols::Stack { uis: vec![first], left: r0.left(), width, parent_clip: r0, n };
    let out = f(&mut cols);
    let bottom = match &cols {
        Cols::Stack { uis, .. } => uis.iter().map(|u| u.min_rect().bottom()).fold(r0.top(), f32::max),
        Cols::Wide(_) => r0.top(),
    };
    ui.allocate_rect(Rect::from_min_max(r0.min, pos2(r0.right(), bottom)), Sense::hover());
    out
}

pub fn columns<R>(ui: &mut Ui, n: usize, f: impl FnOnce(&mut Cols) -> R) -> R {
    columns_min(ui, n, if n >= 3 { 240.0 } else { 320.0 }, f)
}
