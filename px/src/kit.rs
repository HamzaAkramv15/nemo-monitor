//! The pieces every page is made of, drawn the way the other Nemo apps draw theirs: pixel boxes with notched corners and a hard shadow, the Tiny5 face, segmented
//! gauges. A page is a list of blocks; a card measures its blocks first (so its box is the right height), then draws them. Nothing here knows about the monitor's data.

use nemo_px::font::{self, Face};
use nemo_px::gfx::{BoxStyle, C, R};
use nemo_px::ui::{Cur, Tone};

use crate::model::{Act, Ui};

pub const PAD: i32 = 12;
pub const GAP: i32 = 10;
pub const BODY: Face = font::PX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Plain,
    Dim,
    Good,
    Warn,
    Bad,
    Info,
}

pub fn mood_color(ui: &Ui, m: Mood) -> C {
    let t = ui.t;
    match m {
        Mood::Plain => t.text,
        Mood::Dim => t.text_dim,
        Mood::Good => t.ok,
        Mood::Warn => t.warn,
        Mood::Bad => t.err,
        Mood::Info => t.red,
    }
}

#[derive(Clone)]
pub enum B {
    /// a heading with a little red square
    H(String),
    /// a heading with a pixel icon
    Hi(&'static str, String),
    /// a wrapped paragraph
    T(String, Mood),
    /// a label and its value on one line
    Kv(String, String, Mood),
    /// a segmented gauge with a label on the left and a value on the right
    Bar(String, f32, String, Mood),
    /// a line chart: values, the highest the axis shows, a caption
    Chart(Vec<f32>, f32, String, Mood),
    Gap(i32),
    /// buttons in a row: (label, action, tone, enabled)
    Btns(Vec<(String, Act, Tone, bool)>),
    /// a line that can be clicked (a list row): text, right-hand text, action, selected
    Row(String, String, Act, bool, Mood),
    /// a thin rule
    Rule,
    /// a process row: name, processor %, memory text, memory fraction, action, selected
    Proc(String, f32, String, f32, Act, bool),
}

pub fn height(ui: &mut Ui, b: &B, w: i32) -> i32 {
    let lh = ui.f.line(BODY) + 4;
    match b {
        B::H(_) | B::Hi(..) => lh + 8,
        B::Proc(..) => lh + 8,
        B::T(s, _) => ui.f.wrap_height(BODY, s, w, 40) + 4,
        B::Kv(..) => lh,
        B::Bar(..) => lh + 4,
        B::Chart(..) => 96,
        B::Gap(n) => *n,
        B::Btns(_) => 30,
        B::Row(..) => lh + 6,
        B::Rule => 9,
    }
}

pub fn blocks_height(ui: &mut Ui, bs: &[B], w: i32) -> i32 {
    bs.iter().map(|b| height(ui, b, w)).sum()
}

fn draw_block(ui: &mut Ui, b: &B, r: R) -> i32 {
    let t = ui.t;
    let lh = ui.f.line(BODY) + 4;
    match b {
        B::H(s) => {
            ui.cv.fill(R::new(r.x, r.y + lh / 2 - 1, 6, 6), t.red);
            ui.text_in(BODY, R::new(r.x + 14, r.y, r.w - 14, lh), s, t.text_dim);
            ui.cv.fill(R::new(r.x, r.y + lh + 4, r.w, 1), t.border.alpha(0.6));
            lh + 8
        }
        B::Hi(icon, s) => {
            ui.cv.icon(icon, r.x, r.y + lh / 2 - 7, 2, t.red);
            ui.text_in(BODY, R::new(r.x + 22, r.y, r.w - 22, lh), s, t.text_hi);
            ui.cv.fill(R::new(r.x, r.y + lh + 4, r.w, 1), t.border.alpha(0.6));
            lh + 8
        }
        B::Proc(name, cpu, mem, mf, act, sel) => {
            let rr = R::new(r.x - 4, r.y, r.w + 8, lh + 6);
            let hov = ui.hover(rr);
            if *sel {
                ui.cv.fill(rr, t.selection);
                ui.cv.fill(R::new(rr.x, rr.y, 3, rr.h), t.red);
            } else if hov {
                ui.cv.fill(rr, t.surface_hi.alpha(0.6));
            }
            let namew = r.w * 2 / 5;
            ui.text_in(BODY, R::new(r.x + 4, r.y + 3, namew, lh), name, t.text);
            // processor: a small gauge and the number
            let gx = r.x + namew + 12;
            let gw = (r.w - namew - 12) / 2 - 70;
            let c = if *cpu >= 60.0 { t.err } else if *cpu >= 25.0 { t.warn } else { t.red };
            ui.cv.gauge(R::new(gx, r.y + 8, gw.max(30), lh - 10), (gw / 6).max(4), (*cpu / 100.0).min(1.0), c, t.surface_hi, 1);
            ui.text_right(BODY, R::new(gx + gw.max(30) + 4, r.y + 3, 54, lh), &format!("{cpu:.0} %"), t.text_dim);
            let mx = gx + gw.max(30) + 70;
            let mw = (r.right() - mx - 90).max(30);
            ui.cv.gauge(R::new(mx, r.y + 8, mw, lh - 10), (mw / 6).max(4), *mf, t.ok.lerp(t.text_dim, 0.3), t.surface_hi, 1);
            ui.text_right(BODY, R::new(r.right() - 84, r.y + 3, 84, lh), mem, t.text_dim);
            ui.zone(rr, act.clone(), Cur::Pointer);
            lh + 8
        }
        B::T(s, m) => {
            let c = mood_color(ui, *m);
            ui.wrap(BODY, R::new(r.x, r.y, r.w, 4000), s, c, 40) + 4
        }
        B::Kv(k, v, m) => {
            ui.text_in(BODY, R::new(r.x, r.y, r.w / 2, lh), k, t.text_dim);
            let c = mood_color(ui, *m);
            let vw = ui.w(BODY, v).min(r.w * 3 / 5);
            ui.text_in(BODY, R::new(r.right() - vw, r.y, vw, lh), v, c);
            lh
        }
        B::Bar(label, frac, value, m) => {
            let c = mood_color(ui, if *m == Mood::Plain { Mood::Info } else { *m });
            let lw = (r.w * 2 / 5).min(ui.w(BODY, label) + 4);
            ui.text_in(BODY, R::new(r.x, r.y, lw, lh), label, t.text);
            let vw = ui.w(BODY, value) + 2;
            let gx = r.x + lw + 8;
            let gw = (r.right() - vw - 8 - gx).max(20);
            ui.cv.gauge(R::new(gx, r.y + 4, gw, lh - 8), (gw / 8).max(4), *frac, c, t.surface_hi, 2);
            ui.text_right(BODY, R::new(r.right() - vw, r.y, vw, lh), value, t.text_dim);
            lh + 4
        }
        B::Chart(data, max, caption, m) => {
            let c = mood_color(ui, if *m == Mood::Plain { Mood::Info } else { *m });
            let box_ = R::new(r.x, r.y, r.w, 84);
            ui.cv.pxbox(box_, &BoxStyle::new(t.code_bg, t.border));
            let inner = R::new(box_.x + 40, box_.y + 5, box_.w - 46, box_.h - 10);
            for i in 0..=3 {
                let gy = inner.y + inner.h * i / 3;
                ui.cv.fill(R::new(inner.x, gy.min(inner.bottom() - 1), inner.w, 1), t.border.alpha(if i == 3 { 0.9 } else { 0.4 }));
            }
            let small = font::px(12);
            ui.text_in(small, R::new(box_.x + 4, inner.y - 3, 34, 14), &format!("{:.0}", max), t.text_faint);
            ui.text_in(small, R::new(box_.x + 4, inner.bottom() - 12, 34, 14), "0", t.text_faint);
            if data.len() >= 2 && *max > 0.0 {
                let n = (inner.w / 3).max(2) as usize;
                let mut last_top = inner.bottom();
                for i in 0..n {
                    let k = i as f32 / (n - 1) as f32 * (data.len() - 1) as f32;
                    let (a, b2) = (k.floor() as usize, (k.ceil() as usize).min(data.len() - 1));
                    let v = data[a] + (data[b2] - data[a]) * (k - a as f32);
                    let hh = ((v / *max).clamp(0.0, 1.0) * (inner.h - 2) as f32).round() as i32;
                    let x = inner.x + i as i32 * 3;
                    let top = inner.bottom() - hh - 1;
                    // the area under the line fades toward the bottom, the line itself is solid and joins its neighbours
                    ui.cv.fill(R::new(x, top, 2, hh.max(1)), c.alpha(0.22));
                    ui.cv.fill(R::new(x, top.min(last_top), 2, (top - last_top).abs().max(2)), c);
                    last_top = top;
                }
                let now = *data.last().unwrap_or(&0.0);
                let tag = format!("{now:.0}");
                let tw = ui.w(small, &tag) + 8;
                let ty = (inner.bottom() - ((now / *max).clamp(0.0, 1.0) * (inner.h - 2) as f32) as i32 - 8).clamp(inner.y, inner.bottom() - 14);
                ui.cv.pxbox(R::new(inner.right() - tw - 2, ty, tw, 14), &BoxStyle::new(c, c));
                ui.text_center(small, R::new(inner.right() - tw - 2, ty, tw, 14), &tag, t.bg);
            } else {
                ui.text_center(BODY, inner, "not enough readings yet", t.text_faint);
            }
            ui.text_in(BODY, R::new(r.x, box_.bottom() + 1, r.w, lh - 6), caption, t.text_faint);
            96
        }
        B::Gap(n) => *n,
        B::Btns(list) => {
            let mut x = r.x;
            for (label, act, tone, en) in list {
                let w = ui.w(BODY, label) + 28;
                if x + w > r.right() {
                    break;
                }
                ui.button(R::new(x, r.y, w, 26), label, "", *tone, false, *en, act.clone());
                x += w + 8;
            }
            30
        }
        B::Row(text, right, act, sel, m) => {
            let rr = R::new(r.x - 4, r.y, r.w + 8, lh + 4);
            let hov = ui.hover(rr);
            if *sel {
                ui.cv.fill(rr, t.selection);
            } else if hov {
                ui.cv.fill(rr, t.surface_hi.alpha(0.6));
            }
            let c = mood_color(ui, *m);
            let rw = ui.w(BODY, right).min(r.w / 2);
            ui.text_in(BODY, R::new(r.x, r.y + 2, r.w - rw - 8, lh), text, c);
            ui.text_right(BODY, R::new(r.right() - rw, r.y + 2, rw, lh), right, t.text_dim);
            ui.zone(rr, act.clone(), Cur::Pointer);
            lh + 6
        }
        B::Rule => {
            ui.cv.fill(R::new(r.x, r.y + 4, r.w, 1), t.border);
            9
        }
    }
}

/// a card: a pixel box around the blocks; returns its height
pub fn card(ui: &mut Ui, x: i32, y: i32, w: i32, bs: &[B]) -> i32 {
    let inner = w - PAD * 2;
    let h = blocks_height(ui, bs, inner) + PAD * 2;
    let t = ui.t;
    ui.cv.pxbox(R::new(x, y, w, h), &BoxStyle::new(t.surface, t.border).shadow(2));
    let mut cy = y + PAD;
    for b in bs {
        cy += draw_block(ui, b, R::new(x + PAD, cy, inner, 4000));
    }
    h
}

/// cards in a column, `gap` apart; returns the bottom
pub fn stack(ui: &mut Ui, x: i32, mut y: i32, w: i32, cards: &[Vec<B>]) -> i32 {
    for c in cards {
        y += card(ui, x, y, w, c) + GAP;
    }
    y
}

/// the same for two columns side by side; returns the bottom of the taller
pub fn columns(ui: &mut Ui, x: i32, y: i32, w: i32, left: &[Vec<B>], right: &[Vec<B>]) -> i32 {
    let cw = (w - GAP) / 2;
    let a = stack(ui, x, y, cw, left);
    let b = stack(ui, x + cw + GAP, y, w - cw - GAP, right);
    a.max(b)
}

/// the big verdict: a segmented ring replaced by a block gauge and a number, then the sentence. Returns the height.
pub fn hero(ui: &mut Ui, x: i32, y: i32, w: i32, score: u32, mood: Mood, head: &str, sub: &str, btns: Vec<(String, Act, Tone, bool)>) -> i32 {
    let t = ui.t;
    let big = font::px(48);
    let h = 132;
    ui.cv.pxbox(R::new(x, y, w, h), &BoxStyle::new(t.surface, mood_color(ui, mood).lerp(t.border, 0.5)).shadow(3));
    let c = mood_color(ui, mood);
    // the number in a square plate, a gauge under it
    let plate = R::new(x + PAD, y + PAD, 96, h - PAD * 2);
    ui.cv.pxbox(plate, &BoxStyle::new(t.code_bg, c).bevel(false));
    ui.text_center(big, R::new(plate.x, plate.y + 10, plate.w, 48), &score.to_string(), c);
    ui.text_center(BODY, R::new(plate.x, plate.y + 62, plate.w, 18), "out of 100", t.text_dim);
    ui.cv.gauge(R::new(plate.x + 10, plate.bottom() - 18, plate.w - 20, 8), 10, score as f32 / 100.0, c, t.surface_hi, 2);
    let tx = plate.right() + 16;
    ui.text_in(font::px(24), R::new(tx, y + PAD, x + w - tx - PAD, 28), head, t.text_hi);
    ui.wrap(BODY, R::new(tx, y + PAD + 34, x + w - tx - PAD, 40), sub, t.text_dim, 2);
    let mut bx = tx;
    for (label, act, tone, en) in btns {
        let bw = ui.w(BODY, &label) + 28;
        if bx + bw > x + w - PAD {
            break;
        }
        ui.button(R::new(bx, y + h - PAD - 28, bw, 28), &label, "", tone, false, en, act);
        bx += bw + 8;
    }
    h + GAP
}

pub struct Tile {
    pub icon: &'static str,
    pub name: String,
    pub big: String,
    pub unit: String,
    pub sub: String,
    pub frac: f32,
    pub mood: Mood,
    pub hist: Vec<f32>,
    pub act: Act,
}

/// a row of big instrument tiles: icon and name, the number large, a gauge, a sentence, and the recent history drawn faintly behind
pub fn tiles(ui: &mut Ui, x: i32, y: i32, w: i32, ts: &[Tile]) -> i32 {
    let t = ui.t;
    let n = ts.len().max(1) as i32;
    let cols = if w < 760 { 2 } else { n };
    let tw = (w - GAP * (cols - 1)) / cols;
    let th = 150;
    for (i, tile) in ts.iter().enumerate() {
        let (cx, cy) = (x + (i as i32 % cols) * (tw + GAP), y + (i as i32 / cols) * (th + GAP));
        let r = R::new(cx, cy, tw, th);
        let c = mood_color(ui, tile.mood);
        let hov = ui.hover(r);
        ui.cv.pxbox(r, &BoxStyle::new(if hov { t.surface_hi } else { t.surface }, if hov { c } else { t.border }).shadow(2));
        // history behind the number
        if tile.hist.len() >= 2 {
            let inner = R::new(cx + 6, cy + 54, tw - 12, 46);
            let mx = tile.hist.iter().cloned().fold(1.0, f32::max).max(tile.frac * 100.0).max(1.0);
            let m = (tile.hist.len()).min((inner.w / 2) as usize).max(2);
            for i in 0..m {
                let v = tile.hist[tile.hist.len() - m + i];
                let hh = ((v / mx).clamp(0.0, 1.0) * inner.h as f32) as i32;
                ui.cv.fill(R::new(inner.x + i as i32 * (inner.w / m as i32), inner.bottom() - hh, (inner.w / m as i32).max(1), hh.max(1)), c.alpha(0.16));
            }
        }
        ui.cv.icon(tile.icon, cx + PAD, cy + PAD, 2, c);
        ui.text_in(BODY, R::new(cx + PAD + 22, cy + PAD - 2, tw - PAD * 2 - 22, 20), &tile.name, t.text_dim);
        let bw = ui.w(font::px(48), &tile.big);
        ui.text_in(font::px(48), R::new(cx + PAD, cy + 34, tw, 52), &tile.big, c);
        ui.text_in(BODY, R::new(cx + PAD + bw + 6, cy + 60, tw - bw - PAD * 2, 20), &tile.unit, t.text_dim);
        ui.cv.gauge(R::new(cx + PAD, cy + 94, tw - PAD * 2, 8), ((tw - PAD * 2) / 8).max(4), tile.frac, c, t.surface_hi, 2);
        ui.wrap(BODY, R::new(cx + PAD, cy + 108, tw - PAD * 2, 36), &tile.sub, t.text_dim, 2);
        ui.zone(r, tile.act.clone(), Cur::Pointer);
    }
    let rows = (ts.len() as i32 + cols - 1) / cols;
    rows * (th + GAP)
}
