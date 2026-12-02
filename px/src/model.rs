//! The window's state and its drawing. Every number comes from the core (the hub's readings, the classic snapshot, the desktop's own health); this file only
//! decides where things go. Pages are in `pages.rs`.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use nemo_monitor_core::data::{self, SharedRef, Slow, Snapshot};
use nemo_monitor_core::diagnostics::{self, Check, Thresholds};
use nemo_monitor_core::hub::{self, HubRef};
use nemo_monitor_core::investigate::Answer;
use nemo_monitor_core::nemo::Fetched;
use nemo_monitor_core::state::History;
use nemo_px::gfx::R;
use nemo_px::ui::Cur;

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Block,
    Bg,
    Tab(usize),
    Btn(&'static str),
    /// a row of the list on the page (an index)
    Pick(usize),
    Ask(usize),
}

impl nemo_px::ui::Action for Act {
    fn block() -> Self {
        Act::Block
    }
}
pub type Ui<'a, 'b> = nemo_px::ui::Ui<'a, 'b, Act>;

pub enum Fx {
    Close,
    /// start another program (the classic window for a page that is not drawn here yet)
    Spawn(String, Vec<(String, String)>),
    Copy(String),
}

pub const TABS: &[(&str, &str)] = &[
    ("Overview", "gauge"),
    ("Health", "check"),
    ("Processes", "term"),
    ("Performance", "bolt"),
    ("Details", "keys"),
    ("Timeline", "pin"),
    ("Investigate", "search"),
    ("Startup", "power"),
    ("Storage", "folder"),
    ("Network", "float"),
    ("Hardware", "gear"),
    ("Cleanup", "trash"),
    ("History", "leaf"),
    ("Diagnostics", "calc"),
    ("Settings", "gear"),
];
pub const SIDEBAR: i32 = 188;

pub struct M {
    pub look: nemo_px::look::Look,
    pub w: i32,
    pub h: i32,
    pub tab: usize,
    pub scroll: Vec<i32>,
    pub content_h: i32,
    pub ptr: Option<(f64, f64)>,
    pub shared: SharedRef,
    pub hub: HubRef,
    pub snap: Option<Snapshot>,
    pub slow: Slow,
    pub hist: History,
    pub findings: Vec<Check>,
    pub health: Option<Fetched>,
    pub health_rx: Option<std::sync::mpsc::Receiver<Fetched>>,
    pub health_at: Option<Instant>,
    pub seen_seq: u64,
    pub prefs: nemo_monitor_core::prefs::Prefs,
    pub record_flag: Arc<std::sync::atomic::AtomicBool>,
    pub sel: Option<usize>,
    pub confirm: bool,
    pub answer: Option<Answer>,
    pub boot_text: Option<String>,
    pub fx: Vec<Fx>,
    pub toast: Option<(String, Instant)>,
    pub full: bool,
    pub active_at: Instant,
}

impl M {
    pub fn new(look: nemo_px::look::Look, repaint: Option<Arc<dyn Fn() + Send + Sync>>) -> M {
        let shared: SharedRef = Arc::new(Mutex::new(data::Shared::default()));
        data::spawn(shared.clone(), repaint.clone());
        let prefs = nemo_monitor_core::prefs::load();
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(prefs.record));
        let hub: HubRef = Default::default();
        hub::spawn(hub.clone(), hub::Options { fs: nemo_monitor_core::metric::Fs::real(), path: nemo_monitor_core::store::default_path(), record: flag.clone(), every_ms: 5000, keep_days: prefs.keep_days }, repaint);
        M {
            look,
            w: 1100,
            h: 720,
            tab: 0,
            scroll: vec![0; TABS.len()],
            content_h: 0,
            ptr: None,
            shared,
            hub,
            snap: None,
            slow: Slow::default(),
            hist: History::default(),
            findings: vec![],
            health: None,
            health_rx: None,
            health_at: None,
            seen_seq: 0,
            prefs,
            record_flag: flag,
            sel: None,
            confirm: false,
            answer: None,
            boot_text: None,
            fx: vec![],
            toast: None,
            full: false,
            active_at: Instant::now(),
        }
    }

    /// a model for the offscreen pictures: no threads, a readings fixture is put in by the caller
    pub fn bare(look: nemo_px::look::Look) -> M {
        let mut m = M::new(look, None);
        m.prefs.record = false;
        m
    }

    pub fn title(&self) -> String {
        format!("Nemo Monitor · {}", TABS[self.tab].0)
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    /// pull what the collector threads produced; true when something changed (a new frame is needed)
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        let (snap, slow) = {
            let g = self.shared.lock().unwrap();
            let snap = if g.seq != self.seen_seq { g.snap.clone().map(|s| (s, g.seq)) } else { None };
            (snap, g.slow.clone())
        };
        self.slow = slow;
        if let Some((s, sq)) = snap {
            self.hist.push(&s);
            self.seen_seq = sq;
            if sq % 5 == 0 {
                let mut cpu: std::collections::HashMap<&str, f32> = Default::default();
                let mut mem: std::collections::HashMap<&str, u64> = Default::default();
                for p in &s.procs {
                    *cpu.entry(p.name.as_str()).or_default() += p.cpu;
                    *mem.entry(p.name.as_str()).or_default() += p.mem;
                }
                let mut c: Vec<(String, f32)> = cpu.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
                c.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                c.truncate(10);
                let mut m: Vec<(String, u64)> = mem.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
                m.sort_by(|a, b| b.1.cmp(&a.1));
                m.truncate(10);
                if let Ok(mut h) = self.hub.lock() {
                    h.feed_procs(c, m);
                }
            }
            self.findings = diagnostics::run(&s, &self.slow, &self.hist, &Thresholds::default());
            self.snap = Some(s);
            changed = true;
        }
        // the desktop's own health: asked in a thread, once a minute, and once when the page opens
        if let Some(rx) = &self.health_rx {
            if let Ok(f) = rx.try_recv() {
                if let Ok(mut h) = self.hub.lock() {
                    h.feed_slow(Some(f.clone()), None);
                }
                self.health = Some(f);
                self.health_rx = None;
                changed = true;
            }
        }
        if self.health_rx.is_none() && self.health_at.map(|t| t.elapsed().as_secs() >= 60).unwrap_or(true) {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(nemo_monitor_core::nemo::fetch());
            });
            self.health_rx = Some(rx);
            self.health_at = Some(Instant::now());
        }
        if self.toast.as_ref().map(|t| t.1.elapsed().as_secs() >= 4).unwrap_or(false) {
            self.toast = None;
            changed = true;
        }
        changed || self.tab == 0 || self.tab == 3 || self.tab == 4
    }

    pub fn goto(&mut self, tab: usize) {
        self.tab = tab.min(TABS.len() - 1);
        self.sel = None;
        self.answer = None;
    }

    pub fn wheel(&mut self, d: f32) {
        let max = (self.content_h - self.h + 24).max(0);
        let s = &mut self.scroll[self.tab];
        *s = (*s + (d * 56.0) as i32).clamp(0, max);
    }

    pub fn btn(&mut self, id: &'static str) {
        crate::pages::button(self, id);
    }

    pub fn click(&mut self, a: Act) {
        match a {
            Act::Tab(i) => self.goto(i),
            Act::Btn(b) => self.btn(b),
            Act::Pick(i) => self.sel = if self.sel == Some(i) { None } else { Some(i) },
            Act::Ask(i) => crate::pages::ask(self, i),
            Act::Block | Act::Bg => {}
        }
    }
}

pub fn draw(ui: &mut Ui, m: &mut M) {
    let t = ui.t;
    let (w, h) = (m.w, m.h);
    ui.cv.clear(t.bg.alpha(t.glass.max(0.92)));
    ui.zone(R::new(0, 0, w, h), Act::Bg, Cur::Default);
    // the sidebar
    let side = R::new(0, 0, SIDEBAR, h);
    ui.cv.fill(side, t.panel.alpha(0.96));
    ui.cv.fill(R::new(SIDEBAR - 1, 0, 1, h), t.border);
    ui.text_in(nemo_px::font::px(24), R::new(14, 10, SIDEBAR - 20, 30), "Monitor", t.text_hi);
    let row_h = ((h - 150) / TABS.len() as i32).clamp(22, 30);
    for (i, (name, icon)) in TABS.iter().enumerate() {
        let r = R::new(0, 48 + i as i32 * row_h, SIDEBAR - 1, row_h);
        let on = i == m.tab;
        let hov = ui.hover(r);
        if on {
            ui.cv.fill(r, t.selection);
            ui.cv.fill(R::new(0, r.y, 3, r.h), t.red);
        } else if hov {
            ui.cv.fill(r, t.surface_hi.alpha(0.5));
        }
        ui.cv.icon(icon, 14, r.y + (r.h - 14) / 2, 2, if on { t.red } else { t.text_dim });
        ui.text_in(crate::kit::BODY, R::new(40, r.y, SIDEBAR - 48, r.h), &name.to_lowercase(), if on { t.text_hi } else { t.text });
        ui.zone(r, Act::Tab(i), Cur::Pointer);
    }
    // live: the two numbers people look at most, always visible
    if let Some(s) = &m.snap {
        let by = h - 92;
        ui.cv.fill(R::new(10, by - 8, SIDEBAR - 21, 1), t.border);
        let mem = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
        for (k, (label, v)) in [("cpu", s.cpu_total / 100.0), ("memory", mem)].into_iter().enumerate() {
            let y0 = by + k as i32 * 40;
            ui.text_in(crate::kit::BODY, R::new(14, y0, 90, 18), label, t.text_dim);
            ui.text_right(crate::kit::BODY, R::new(SIDEBAR - 80, y0, 64, 18), &format!("{:.0} %", v * 100.0), t.text);
            let c = if v > 0.85 { t.err } else if v > 0.6 { t.warn } else { t.red };
            ui.cv.gauge(R::new(14, y0 + 20, SIDEBAR - 36, 8), 14, v, c, t.surface_hi, 2);
        }
    }
    // the page
    let area = R::new(SIDEBAR, 0, w - SIDEBAR, h);
    ui.cv.push_clip(area);
    let x = SIDEBAR + 16;
    let cw = (w - SIDEBAR - 32 - 6).max(200);
    let top = 14 - m.scroll[m.tab];
    let bottom = crate::pages::page(ui, m, x, top, cw);
    ui.cv.pop_clip();
    m.content_h = bottom - top + 14;
    // a thin scroll bar when the page is longer than the window
    if m.content_h > h {
        let frac = h as f32 / m.content_h as f32;
        let bh = ((h as f32) * frac).max(24.0) as i32;
        let by = ((m.scroll[m.tab] as f32 / (m.content_h - h).max(1) as f32) * (h - bh) as f32) as i32;
        ui.cv.fill(R::new(w - 5, by, 3, bh), t.border.lerp(t.red, 0.5));
    }
    if let Some((s, _)) = &m.toast {
        let tw = ui.w(crate::kit::BODY, s) + 28;
        let r = R::new(SIDEBAR + (w - SIDEBAR - tw) / 2, h - 48, tw, 30);
        ui.cv.pxbox(r, &nemo_px::gfx::BoxStyle::new(t.surface_hi, t.red).shadow(3));
        ui.text_center(crate::kit::BODY, r, s, t.text_hi);
    }
}
