//! Application shell: sidebar, header with level switch, status bar, data plumbing.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, Frame, Margin, Rect, RichText, Sense, Stroke};

use crate::data::{self, Shared, SharedRef, Slow, Snapshot};
use crate::history::{self, Sample, UsageStore};
use crate::report;
use crate::why::{self, Why};
use crate::diagnostics::{self, Check, Sev};
use crate::icons::{self, Icon};
use crate::level::{self, Level};
use crate::state::{History, Section, Tab};
use crate::theme::*;
use crate::ui::{self, Ctx};
use crate::widgets::*;

pub struct App {
    shared: SharedRef,
    style_stamp: Vec<Option<std::time::SystemTime>>,
    seen_seq: u64,
    seen_slow: u64,
    snap: Option<Snapshot>,
    slow: Slow,
    hist: History,
    findings: Vec<Check>,
    level: Level,
    tab: Tab,
    procs: ui::processes::ProcState,
    perf: ui::performance::PerfState,
    start: ui::startup::StartState,
    storage: ui::storage::StorageState,
    net: ui::network::NetState,
    diag: ui::diagnostics::DiagState,
    cleanup: ui::cleanup::CleanupState,
    hist_ui: ui::history::HistoryState,
    health: ui::health::HealthState,
    hub: nemo_monitor_core::hub::HubRef,
    env: ui::Env,
    details: ui::details::DetailState,
    timeline: ui::timeline::TimelineState,
    invest: ui::investigate::InvState,
    prefs: ui::prefs::PrefsState,
    health_fed: Option<std::time::Instant>,
    last: std::collections::HashMap<Section, Tab>,
    tour_frames: u64,
    drive: Option<crate::drive::Driver>,
    tour_step: usize,
    cleanup_open: bool,
    inv_open: bool,
    saved_level: u8,
    changes: ui::ChangesView,
    snapshots: Vec<nemo_monitor_core::changes::Snapshot>,
    changes_stamp: u64,
    samples: Vec<Sample>,
    usage: UsageStore,
    why: Option<Why>,
    toast: Option<(String, std::time::Instant, bool)>,
    shot: Option<(String, std::time::Instant, bool)>,
}

/// the icon of a section in the sidebar
fn section_icon(sec: Section) -> Icon {
    match sec {
        Section::Overview => Icon::Overview,
        Section::Processes => Icon::Processes,
        Section::Performance => Icon::Performance,
        Section::Startup => Icon::Startup,
        Section::History => Icon::History,
        Section::Checkup => Icon::Health,
        Section::Computer => Icon::Hardware,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::theme::apply(&cc.egui_ctx);
        let shared: SharedRef = Arc::new(Mutex::new(Shared::default()));
        let repaint = cc.egui_ctx.clone();
        let hub: nemo_monitor_core::hub::HubRef = Default::default();
        let mut prefs0 = nemo_monitor_core::prefs::load();
        // someone who already has a history keeps recording: the switch starts where their data says they were
        if !nemo_monitor_core::prefs::path().exists() && !history::load_samples(14).is_empty() {
            prefs0.record = true;
            let _ = nemo_monitor_core::prefs::save(&prefs0);
        }
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(prefs0.record));
        {
            let repaint = cc.egui_ctx.clone();
            nemo_monitor_core::hub::spawn(hub.clone(), nemo_monitor_core::hub::Options { fs: nemo_monitor_core::metric::Fs::real(), path: nemo_monitor_core::store::default_path(), record: flag.clone(), every_ms: 5000, keep_days: prefs0.keep_days }, Some(Arc::new(move || repaint.request_repaint())));
        }
        data::spawn(shared.clone(), Some(std::sync::Arc::new(move || repaint.request_repaint())));
        // Optional start-up overrides (handy for demos and screenshots).
        let tab = match std::env::var("NEMO_MONITOR_TAB").ok().as_deref() {
            Some("processes") => Tab::Processes,
            Some("performance") | Some("processor") => Tab::Performance,
            Some("memory") => Tab::Memory,
            Some("graphics") | Some("gpu") => Tab::Graphics,
            Some("storage") => Tab::Storage,
            Some("cleanup") => Tab::Cleanup,
            Some("network") => Tab::Network,
            Some("power") => Tab::Power,
            Some("startup") => Tab::Startup,
            Some("timeline") => Tab::Timeline,
            Some("history") => Tab::History,
            Some("diagnostics") | Some("checkup") => Tab::Diagnostics,
            Some("health") => Tab::Health,
            Some("details") => Tab::Details,
            Some("hardware") => Tab::Hardware,
            Some("settings") => Tab::Settings,
            _ => Tab::Overview,
        };
        let level = match std::env::var("NEMO_MONITOR_LEVEL").ok().as_deref() {
            Some("intermediate") | Some("technical") => Level::Intermediate,
            Some("advanced") => Level::Advanced,
            // no word given: the level the person last chose (kept across restarts), else the gentlest
            _ => match nemo_monitor_core::prefs::load().level {
                2 => Level::Intermediate,
                3 => Level::Advanced,
                _ => Level::Beginner,
            },
        };
        App {
            shared,
            seen_seq: 0,
            seen_slow: 0,
            snap: None,
            slow: Slow::default(),
            hist: History::default(),
            findings: vec![],
            level,
            tab,
            procs: Default::default(),
            hub,
            env: Default::default(),
            details: Default::default(),
            timeline: Default::default(),
            invest: Default::default(),
            prefs: ui::prefs::PrefsState::new(prefs0, flag),
            health_fed: None,
            last: Default::default(),
            tour_frames: 0,
            drive: crate::drive::Driver::from_env(),
            tour_step: 0,
            cleanup_open: false,
            inv_open: false,
            changes: Default::default(),
            snapshots: nemo_monitor_core::changes::load(),
            changes_stamp: 0,
            saved_level: match level { Level::Beginner => 1, Level::Intermediate => 2, Level::Advanced => 3 },
            perf: Default::default(),
            start: Default::default(),
            storage: Default::default(),
            net: Default::default(),
            diag: Default::default(),
            cleanup: Default::default(),
            hist_ui: Default::default(),
            health: Default::default(),
            samples: history::load_samples(14),
            usage: UsageStore::load(),
            why: None,
            toast: None,
            style_stamp: style_stamp(),
            shot: std::env::var("NEMO_MONITOR_SHOT").ok().map(|p| (p, std::time::Instant::now(), false)),
        }
    }

    /// compare the lists now with the note from about a day ago (and add today's note while the history switch is on)
    fn update_changes(&mut self) {
        use nemo_monitor_core::changes as ch;
        if !self.slow.ready {
            return;
        }
        let now = history::epoch_now();
        let mut startup: Vec<String> = self.slow.startup.iter().filter(|i| i.user_added && !i.disabled).map(|i| i.label.clone()).collect();
        startup.sort();
        let mut failed: Vec<String> = self.slow.failed.iter().map(|u| u.title.clone()).collect();
        failed.sort();
        let mine = ch::Snapshot { at: now, startup, failed };
        let noting = self.prefs.prefs.record;
        if noting {
            if let Some(list) = ch::with_new(self.snapshots.clone(), mine.clone()) {
                let _ = ch::save(&list);
                self.snapshots = list;
            }
        }
        let mut items = vec![];
        let base = ch::baseline(&self.snapshots, now).cloned();
        if let Some(b) = &base {
            items.extend(ch::compare(b, &mine));
        }
        if let Some(m) = ch::memory_change(&self.samples, now).filter(ch::memory_matters) {
            items.push(m);
        }
        self.changes = ui::ChangesView { items, compared: base.is_some(), noting };
    }

    fn pull(&mut self) {
        let (snap, slow) = {
            let g = self.shared.lock().unwrap();
            let snap = if g.seq != self.seen_seq { g.snap.clone().map(|s| (s, g.seq)) } else { None };
            let slow = if g.slow_seq != self.seen_slow { Some((g.slow.clone(), g.slow_seq)) } else { None };
            (snap, slow)
        };
        if let Some((sl, sq)) = slow {
            self.slow = sl;
            self.seen_slow = sq;
            self.update_changes();
        }
        if let Some((mut s, sq)) = snap {
            for p in s.procs.iter_mut() {
                if let Some(x) = self.slow.ps.get(&p.pid) {
                    p.nice = x.nice;
                    p.pri = x.pri;
                    p.threads = x.threads;
                    p.cpu_time_s = x.cpu_time_s;
                }
            }
            self.hist.push(&s);
            if sq % 5 == 0 {
                // the busiest programs by name (threads and helpers of one program added together), for the hub's history and the investigations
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
            // Persist one sample per minute unless the background collector already does it.
            if sq % 60 == 0 && !history::collector_running() && self.prefs.prefs.record {
                let smp = Sample::from_now(&s, &self.slow);
                history::append_sample(&smp);
                self.samples.push(smp);
            }
            if sq % 30 == 0 {
                if let Ok(g) = self.shared.lock() {
                    self.usage = g.usage.clone();
                }
                if history::collector_running() {
                    self.samples = history::load_samples(14);
                }
            }
            self.snap = Some(s);
            self.seen_seq = sq;
            if let Some(s) = &self.snap {
                self.findings = diagnostics::run(s, &self.slow, &self.hist, &self.diag.th);
                self.diag.observe(&self.findings);
            }
        }
    }

    /// the window's own title bar (the Nemo apps draw theirs too): icon, name, drag to move, double click to maximise, a close button
    fn titlebar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("titlebar").exact_height(30.0).frame(Frame::new().fill(c_sidebar()).stroke(Stroke::new(1.0_f32, c_border()))).show(ctx, |ui| {
            let full = ui.max_rect();
            let drag = ui.interact(full, ui.id().with("drag"), Sense::click_and_drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            icons::square(ui.painter(), full.left_center() + vec2(18.0, 0.0), 16.0, Icon::Diagnostics, c_accent());
            ui.painter().text(full.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, "monitor", FontId::proportional(13.0), c_text());
            ui.painter().text(full.left_center() + vec2(96.0, 0.0), Align2::LEFT_CENTER, format!("Nemo {}", env!("CARGO_PKG_VERSION")), FontId::proportional(13.0), c_dim());
            let x = Rect::from_center_size(full.right_center() - vec2(18.0, 0.0), vec2(24.0, 22.0));
            let r = ui.interact(x, ui.id().with("close"), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(x, CornerRadius::same(radius().min(3)), c_btn_hover());
            }
            let (c, k) = (x.center(), 5.0);
            let st = Stroke::new(1.5_f32, if r.hovered() { c_text() } else { c_dim() });
            ui.painter().line_segment([c - vec2(k, k), c + vec2(k, k)], st);
            ui.painter().line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "close"));
            if r.clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let attention = self.findings.iter().filter(|f| f.sev >= Sev::Warn).count();
        // a narrow window gets an icon-only sidebar (the names are in the hover text), so the page keeps its room
        let compact = ctx.screen_rect().width() < 820.0;
        let mut open: Option<Tab> = None;
        egui::SidePanel::left("nav")
            .exact_width(if compact { 52.0 } else { 168.0 })
            .resizable(false)
            .frame(Frame::new().fill(c_sidebar()).inner_margin(Margin { left: 8, right: 8, top: 10, bottom: 10 }).stroke(Stroke::new(1.0_f32, c_border())))
            .show(ctx, |ui| {
                let here = self.tab.section();
                for sec in Section::ALL {
                    let sel = here == sec;
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                    if sel {
                        ui.painter().rect_filled(rect, CornerRadius::same(radius().min(3)), c_accent().gamma_multiply(0.26));
                        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), CornerRadius::ZERO, c_accent());
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(radius().min(3)), c_card());
                    }
                    let col = if sel { c_text() } else { c_dim() };
                    icons::square(ui.painter(), if compact { rect.center() } else { rect.left_center() + vec2(15.0, 0.0) }, 16.0, section_icon(sec), col);
                    if !compact {
                        ui.painter().text(rect.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, crate::i18n::tr(sec.name()).to_lowercase(), FontId::proportional(13.0), col);
                    }
                    crate::drive::reg(&format!("nav {}", sec.name()), rect);
                    let resp = if compact { resp.on_hover_text(crate::i18n::tr(sec.name())) } else { resp };
                    if sec == Section::Checkup && attention > 0 {
                        let worst = if self.findings.iter().any(|f| f.sev == Sev::Bad) { c_bad() } else { c_warn() };
                        let c = if compact { rect.right_top() + vec2(-8.0, 8.0) } else { rect.right_center() - vec2(14.0, 0.0) };
                        ui.painter().rect_filled(Rect::from_center_size(c, vec2(16.0, 16.0)), CornerRadius::ZERO, worst);
                        ui.painter().text(c, Align2::CENTER_CENTER, attention.to_string(), FontId::proportional(11.0), c_on_accent());
                    }
                    let spoken = if sec == Section::Checkup && attention > 0 { format!("{}, {} {}", crate::i18n::tr(sec.name()), attention, crate::i18n::tr("need attention")) } else { crate::i18n::tr(sec.name()).to_string() };
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, spoken.clone()));
                    crate::widgets::focus_ring(ui, &resp, rect);
                    if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)) {
                        open = Some(self.last.get(&sec).copied().unwrap_or(sec.home()));
                    }
                    if resp.clicked() {
                        open = Some(self.last.get(&sec).copied().unwrap_or(sec.home()));
                    }
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    // the settings: one small gear at the bottom
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    let sel = self.tab == Tab::Settings;
                    if sel {
                        ui.painter().rect_filled(rect, CornerRadius::same(radius().min(3)), c_accent().gamma_multiply(0.26));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(radius().min(3)), c_card());
                    }
                    icons::square(ui.painter(), if compact { rect.center() } else { rect.left_center() + vec2(15.0, 0.0) }, 16.0, Icon::Settings, if sel { c_text() } else { c_dim() });
                    if !compact {
                        ui.painter().text(rect.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, crate::i18n::tr("settings"), FontId::proportional(13.0), if sel { c_text() } else { c_dim() });
                    }
                    crate::drive::reg("nav Settings", rect);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, crate::i18n::tr("Settings").to_string()));
                    crate::widgets::focus_ring(ui, &resp, rect);
                    if resp.on_hover_text(crate::i18n::tr("Settings")).clicked() {
                        open = Some(Tab::Settings);
                    }
                    if compact {
                        return;
                    }
                    ui.add_space(S1);
                    ui.label(RichText::new(crate::i18n::tr("live data from this computer.\nnothing leaves it.")).size(11.5).color(c_faint()));
                    ui.add_space(S1);
                    ui.label(RichText::new(crate::i18n::tr("keys 1 2 3: level · Alt+1…7: sections")).size(11.5).color(c_faint()));
                });
            });
        if let Some(t) = open {
            self.open(t);
        }
    }

    fn header(&mut self, ctx: &egui::Context) {
        let mut open: Option<Tab> = None;
        egui::TopBottomPanel::top("top")
            .frame(Frame::new().fill(c_bg()).inner_margin(Margin { left: 18, right: 18, top: 10, bottom: 6 }))
            .show(ctx, |ui| {
                let sec = self.tab.section();
                ui.label(RichText::new(crate::i18n::tr(sec.name()).to_uppercase()).size(24.0).family(egui::FontFamily::Name("pixel".into())).color(c_accent()));
                ui.label(RichText::new(crate::i18n::tr(self.tab.blurb()).to_lowercase()).color(c_dim()));
                ui.add_space(S2);
                // the tabs of the section (a section with one page has none), on a row of their own
                let tabs = sec.tabs();
                if tabs.len() > 1 {
                    ui.horizontal_wrapped(|ui| {
                        let labels: Vec<String> = tabs.iter().map(|t| crate::i18n::tr(t.name()).to_string()).collect();
                        let refs: Vec<&str> = labels.iter().map(|x| x.as_str()).collect();
                        let cur = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
                        if let Some(i) = chips(ui, &refs, cur, c_accent()) {
                            open = Some(tabs[i]);
                        }
                    });
                    ui.add_space(S1);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("view as")).color(c_dim()));
                    let labels: Vec<String> = Level::ALL.iter().map(|l| crate::i18n::tr(l.name()).to_string()).collect();
                    let refs: Vec<&str> = labels.iter().map(|x| x.as_str()).collect();
                    let cur = Level::ALL.iter().position(|l| *l == self.level).unwrap_or(0);
                    if let Some(i) = chips(ui, &refs, cur, level_color(self.level)) {
                        self.level = Level::ALL[i];
                    }
                    // what the levels mean: on hover, not on a row of its own
                    ui.label(RichText::new(crate::i18n::tr("?")).color(c_dim())).on_hover_text(crate::i18n::tr(self.level.tagline()));
                });
            });
        if let Some(t) = open {
            self.open(t);
        }
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.snap else { return };
        egui::TopBottomPanel::bottom("status")
            .frame(Frame::new().fill(c_sidebar()).inner_margin(Margin { left: 22, right: 22, top: 5, bottom: 5 }).stroke(Stroke::new(1.0_f32, c_border())))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = S4;
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), vec2(6.0, 6.0)), CornerRadius::ZERO, c_good());
                    ui.label(RichText::new(crate::i18n::tr("Live")).size(12.0).color(c_dim()));
                    let mp = s.mem_used as f32 * 100.0 / s.mem_total.max(1) as f32;
                    ui.label(RichText::new(format!("CPU {:.0}%", s.cpu_total)).size(12.0).color(c_dim()));
                    ui.label(RichText::new(format!("RAM {:.0}%", mp)).size(12.0).color(c_dim()));
                    if self.level != Level::Beginner {
                        ui.label(RichText::new(format!("Disk r {} w {}", level::rate(s.disk_read_bps), level::rate(s.disk_write_bps))).size(12.0).color(c_dim()));
                        ui.label(RichText::new(format!("Net down {} up {}", level::rate(s.net_rx_bps), level::rate(s.net_tx_bps))).size(12.0).color(c_dim()));
                    }
                    if self.level == Level::Advanced {
                        ui.label(RichText::new(format!("load {:.2}  procs {}  samples {}", s.load.0, s.procs.len(), self.hist.cpu.len())).size(12.0).color(c_dim()));
                    }
                });
            });
    }
}

impl App {
    /// Developer aid: NEMO_MONITOR_SHOT=/path.png saves one frame after 6 s and exits.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, t0, asked)) = self.shot.as_mut() else { return };
        let delay = std::env::var("NEMO_MONITOR_SHOT_DELAY").ok().and_then(|d| d.parse().ok()).unwrap_or(6);
        if !*asked && t0.elapsed() > Duration::from_secs(delay) {
            *asked = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let img = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = img {
            let [w, h] = img.size;
            let mut buf = image::RgbaImage::new(w as u32, h as u32);
            for (i, p) in img.pixels.iter().enumerate() {
                buf.put_pixel((i % w) as u32, (i / w) as u32, image::Rgba([p.r(), p.g(), p.b(), p.a()]));
            }
            let _ = buf.save(&*path);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

/// modification times of the style files every Nemo app reads (style.json and the per-module one)
fn style_stamp() -> Vec<Option<std::time::SystemTime>> {
    [nemo_px::paths::style_file(), nemo_px::paths::style_app_file("monitor")].iter().map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()).collect()
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(d) = self.drive.as_mut() {
            d.hook(ctx, raw_input);
            if let Some(l) = d.level.take() {
                self.level = Level::ALL[(l.clamp(1, 3) - 1) as usize];
            }
            if d.quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // NEMO_MONITOR_TOUR=FILE: visit every page at every level (and every investigation), then write the labels that had no translation to FILE and quit.
        // Used with NEMO_MONITOR_LANG=ru|pt-BR to find what is not translated yet.
        if let Ok(out) = std::env::var("NEMO_MONITOR_TOUR") {
            crate::i18n::audit(true);
            self.tour_frames += 1;
            ctx.request_repaint();
            if self.snap.is_some() && self.seen_seq > 8 && self.tour_frames % 12 == 0 {
                let tabs: Vec<Tab> = Section::ALL.iter().flat_map(|s| s.tabs().iter().copied()).collect();
                let combos = tabs.len() * 3;
                let i = self.tour_step;
                self.tour_step += 1;
                if i < combos {
                    self.level = Level::ALL[i % 3];
                    self.open(tabs[i / 3]);
                } else if i < combos + 8 {
                    let id = nemo_monitor_core::investigate::QUESTIONS[i - combos].0;
                    self.level = Level::Advanced;
                    ui::request(ctx, ui::Req::Investigate(id));
                } else {
                    let mut missed = crate::i18n::take_missed();
                    missed.sort();
                    let _ = std::fs::write(out, missed.join("\n"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if std::env::var("NEMO_MONITOR_DEBUG").is_ok() {
            let r = ctx.screen_rect();
            ctx.debug_painter().text(egui::pos2(300.0, 4.0), egui::Align2::LEFT_TOP, format!("screen {:.0}x{:.0} ppp {:.2} native {:?}", r.width(), r.height(), ctx.pixels_per_point(), ctx.input(|i| i.viewport().inner_rect.map(|r| (r.width(), r.height())))), egui::FontId::monospace(12.0), egui::Color32::YELLOW);
        }
        // the desktop's colours, corners or glass changed (settings → colour): read them again without a restart
        let stamp = style_stamp();
        if stamp != self.style_stamp {
            self.style_stamp = stamp;
            crate::theme::apply(ctx);
        }
        self.pull();
        // the desktop's health: asked for in a thread at start and every five minutes (the overview shows it too)
        self.health.tick(ctx, false);
        ctx.request_repaint_after(Duration::from_millis(500));
        self.screenshot(ctx);

        let mut want: Option<Tab> = None;
        if !ctx.wants_keyboard_input() {
            ctx.input(|i| {
                // Alt+1..7 open the seven sections, Alt+, the settings; 1 2 3 (alone) pick the level
                if i.modifiers.alt {
                    for (n, k) in [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7].into_iter().enumerate() {
                        if i.key_pressed(k) {
                            want = Some(self.last.get(&Section::ALL[n]).copied().unwrap_or(Section::ALL[n].home()));
                        }
                    }
                    if i.key_pressed(egui::Key::Comma) {
                        want = Some(Tab::Settings);
                    }
                } else {
                if i.key_pressed(egui::Key::Num1) { self.level = Level::Beginner; }
                if i.key_pressed(egui::Key::Num2) { self.level = Level::Intermediate; }
                if i.key_pressed(egui::Key::Num3) { self.level = Level::Advanced; }
                }
            });
        }
        if let Some(t) = want {
            self.open(t);
        }

        crate::glossary::window(ctx, self.level);
        if self.seen_seq == 6 && std::env::var("NEMO_MONITOR_REPORT").is_ok() {
            ui::request(ctx, ui::Req::ReportOpen);
        }
        if self.why.is_none() && self.seen_seq == 4 && std::env::var("NEMO_MONITOR_WHY").is_ok() {
            ui::request(ctx, ui::Req::Why);
        }
        // a "Show me" with a target: open the page that holds the thing (the page then picks it out)
        if let Some(f) = ui::peek_focus(ctx) {
            let t = f.target.tab();
            if self.tab != t {
                self.open(t);
            }
        }
        self.handle_requests(ctx);
        self.titlebar(ctx);
        self.sidebar(ctx);
        self.status_bar(ctx);
        self.header(ctx);

        let mut inv_goto: ui::Goto = None;
        if self.inv_open {
            let env = self.env.clone();
            ui::investigate::window(ctx, &env, &mut self.invest, self.level, &mut self.inv_open, &mut inv_goto);
        }
        if let Some(t) = inv_goto {
            self.open(t);
        }
        let mut goto: ui::Goto = None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(c_bg()).inner_margin(Margin { left: 22, right: 22, top: 6, bottom: 12 }))
            .show(ctx, |ui| {
                let Some(snap) = self.snap.as_ref() else {
                    ui.add_space(80.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Reading your computer...")).size(22.0));
                        dim(ui, "The first readings take about a second.");
                        ui.add(egui::Spinner::new().size(28.0));
                    });
                    return;
                };
                // a copy, so that the Health page can borrow its own state mutably while the others read the answer
                let health_now = self.health.got.clone();
                if let Some(f) = &health_now {
                    // hand each new answer of the desktop to the recorder once
                    if self.health_fed != Some(self.health.asked_at()) {
                        self.health_fed = Some(self.health.asked_at());
                        if let Ok(mut h) = self.hub.lock() {
                            h.feed_slow(Some(f.clone()), None);
                        }
                    }
                }
                if let Ok(h) = self.hub.lock() {
                    self.env = ui::Env::of(&h);
                }
                let c = Ctx { snap, slow: &self.slow, hist: &self.hist, level: self.level, findings: &self.findings, seq: self.seen_seq, samples: &self.samples, usage: &self.usage , health: health_now.as_ref(), env: &self.env, changes: &self.changes };
                match self.tab {
                    Tab::Processes => ui::processes::show(ui, &c, &mut self.procs),
                    Tab::Startup => ui::startup::show(ui, &c, &mut self.start),
                    other => {
                        egui::ScrollArea::vertical().id_salt(other.name()).auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_width(ui.available_width() - 6.0);
                            match other {
                                Tab::Overview => ui::overview::show(ui, &c, &mut goto),
                                Tab::Health => ui::health::show(ui, &mut self.health, self.level),
                                Tab::Details => ui::details::show(ui, &self.env, &mut self.details, self.level),
                                Tab::Timeline => {
                                    ui::history::recording_control(ui, &c, &mut self.hist_ui, &mut self.prefs, &self.env);
                                    ui::timeline::show(ui, &self.env, c.samples, &mut self.timeline, self.level)
                                }
                                Tab::Hardware => ui::hardware::show(ui, &self.env, self.level),
                                Tab::Settings => ui::prefs::show(ui, &self.env, &mut self.prefs, self.level),
                                Tab::Performance | Tab::Memory | Tab::Power => {
                                    // the tab bar in the header is the one choice: this page follows it
                                    self.perf.tab = match other { Tab::Performance => 0, Tab::Memory => 1, _ => 2 };
                                    ui::performance::show(ui, &c, &mut self.perf, &mut goto)
                                }
                                Tab::Graphics => ui::graphics::show(ui, &c, &mut goto),
                                Tab::Storage | Tab::Cleanup => {
                                    ui::storage::show(ui, &c, &mut self.storage);
                                    ui.add_space(S3);
                                    let open = std::mem::take(&mut self.cleanup_open);
                                    let mut h = egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("Free up space")).size(15.0).strong()).id_salt("free_up_space").default_open(false);
                                    if open {
                                        h = h.open(Some(true));
                                    }
                                    let r = h.show(ui, |ui| ui::cleanup::show(ui, &c, &mut self.cleanup));
                                    crate::drive::reg("Free up space", r.header_response.rect);
                                }
                                Tab::Network => ui::network::show(ui, &c, &mut self.net),
                                Tab::History => {
                                    ui::history::show(ui, &c, &mut self.hist_ui)
                                }
                                Tab::Diagnostics => ui::diagnostics::show(ui, &c, &mut self.diag, &mut goto),
                                _ => {}
                            }
                        });
                    }
                }
            });
        if std::mem::take(&mut self.hist_ui.goto_settings) {
            self.open(Tab::Settings);
        }
        // remember the level (only when it changes, and never for the scripted or env-forced runs)
        let n = Level::ALL.iter().position(|l| *l == self.level).unwrap_or(0) as u8 + 1;
        if n != self.saved_level {
            self.saved_level = n;
            if std::env::var("NEMO_MONITOR_LEVEL").is_err() && std::env::var("NEMO_MONITOR_SCRIPT").is_err() {
                let mut p = nemo_monitor_core::prefs::load();
                p.level = n;
                let _ = nemo_monitor_core::prefs::save(&p);
            }
        }
        self.why_window(ctx);
        self.toast_overlay(ctx);
        if let Some(t) = goto {
            self.open(t);
        }
    }
}

impl App {
    /// open a page: its section becomes the active one, and the section remembers the tab it was left on
    fn open(&mut self, t: Tab) {
        if t == Tab::Cleanup {
            self.cleanup_open = true;
        }
        let t = t.canonical();
        self.tab = t;
        self.last.insert(t.section(), t);
        if t == Tab::Performance { self.perf.tab = 0 } else if t == Tab::Memory { self.perf.tab = 1 } else if t == Tab::Power { self.perf.tab = 2 }
    }

    fn input<'a>(&'a self, usage: &'a history::DayUsage) -> Option<report::Input<'a>> {
        let snap = self.snap.as_ref()?;
        Some(report::Input { snap, slow: &self.slow, checks: &self.findings, level: self.level, why: self.why.as_ref(), usage, cleanup: self.cleanup.summary(), crashes: &self.slow.crashes })
    }

    fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.toast = Some((m.into(), std::time::Instant::now(), ok));
    }

    fn handle_requests(&mut self, ctx: &egui::Context) {
        let Some(r) = ui::take_request(ctx) else { return };
        let Some(snap) = self.snap.as_ref() else { return };
        match r {
            ui::Req::Why => self.why = Some(why::analyse(snap, &self.slow, &self.hist)),
            ui::Req::Investigate(id) => {
                self.inv_open = true;
                let env = self.env.clone();
                self.invest.ask(&env, id, ctx);
            }
            ui::Req::ReportCopy => {
                let usage = self.usage.recent(7);
                if let Some(inp) = self.input(&usage) {
                    let t = report::text(&inp);
                    ctx.copy_text(t);
                    self.say("Report copied to the clipboard", true);
                }
            }
            ui::Req::ReportOpen => {
                if self.why.is_none() {
                    self.why = Some(why::analyse(snap, &self.slow, &self.hist));
                }
                let usage = self.usage.recent(7);
                let html = match self.input(&usage) {
                    Some(inp) => report::html(&inp),
                    None => return,
                };
                let stamp = history::stamp(history::epoch_now()).replace(' ', "-").replace(':', "");
                let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
                let path = std::env::var("NEMO_MONITOR_REPORT_PATH").unwrap_or_else(|_| format!("{}/Downloads/Nemo Monitor-report-{}.html", home, stamp));
                let dev = std::env::var("NEMO_MONITOR_REPORT_PATH").is_ok();
                match std::fs::write(&path, html) {
                    Ok(_) if dev => self.say("Report written (dev)", true),
                    Ok(_) => {
                        let _ = if cfg!(target_os = "macos") {
                            std::process::Command::new("open").arg(&path).spawn()
                        } else if cfg!(target_os = "windows") {
                            std::process::Command::new("cmd").args(["/C", "start", "", &path]).spawn()
                        } else {
                            std::process::Command::new("xdg-open").arg(&path).spawn()
                        };
                        self.say(format!("Report saved to Downloads and opened ({})", path.rsplit('/').next().unwrap_or("")), true);
                    }
                    Err(e) => self.say(format!("Could not save the report: {}", e), false),
                }
            }
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let Some((m, t, ok)) = self.toast.clone() else { return };
        if t.elapsed().as_secs() >= 6 {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::new("toast")).anchor(Align2::RIGHT_BOTTOM, [-24.0, -44.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            Frame::new().fill(c_raised()).stroke(Stroke::new(1.5_f32, if ok { c_good() } else { c_bad() })).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_max_width(420.0);
                ui.horizontal(|ui| {
                    status_icon(ui, if ok { Sev::Good } else { Sev::Bad }, 18.0);
                    ui.add(egui::Label::new(RichText::new(m).color(c_text())).wrap());
                });
            });
        });
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn why_window(&mut self, ctx: &egui::Context) {
        let Some(w) = self.why.clone() else { return };
        let level = self.level;
        let mut open = true;
        let mut recheck = false;
        let mut goto = None;
        egui::Window::new(RichText::new(crate::i18n::tr("Why is my computer slow?")).strong().size(16.0))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, -10.0])
            .show(ctx, |ui| {
                ui.set_width(580.0);
                ui.horizontal(|ui| {
                    status_icon(ui, if w.cause == why::Cause::Nothing { Sev::Good } else { Sev::Warn }, 28.0);
                    ui.add(egui::Label::new(RichText::new(&w.headline).size(19.0).strong()).wrap());
                });
                ui.add_space(S1);
                ui.horizontal(|ui| {
                    pill(ui, &format!("{} confidence", w.confidence), match w.confidence { "High" => c_good(), "Medium" => c_warn(), _ => c_dim() });
                    pill(ui, level.name(), level_color(level));
                });
                ui.add_space(S2);
                ui.add(egui::Label::new(RichText::new(level.pick(&w.b, &w.i, &w.a)).size(14.5).color(c_text())).wrap());
                if level != Level::Beginner && !w.evidence.is_empty() {
                    ui.add_space(S2);
                    small_caps(ui, "Evidence");
                    for e in &w.evidence {
                        ui.label(format!("- {}", e));
                    }
                }
                if !w.steps.is_empty() {
                    ui.add_space(S2);
                    small_caps(ui, level.pick("What you can do", "Suggested steps", "Remediation"));
                    for (i, s) in w.steps.iter().enumerate() {
                        ui.add(egui::Label::new(format!("{}. {}", i + 1, s)).wrap());
                    }
                }
                ui.add_space(S2);
                egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("What else we checked")).color(c_dim())).default_open(level != Level::Beginner).show(ui, |ui| {
                    for (t, ok) in &w.ruled_out {
                        ui.horizontal(|ui| {
                            status_icon(ui, if *ok { Sev::Good } else { Sev::Warn }, 15.0);
                            ui.label(RichText::new(t).color(if *ok { c_dim() } else { c_text() }));
                        });
                    }
                });
                ui.add_space(S2);
                ui.horizontal(|ui| {
                    if let Some(t) = w.tab {
                        if primary(ui, format!("Open {}", t.name())).clicked() {
                            goto = Some(t);
                        }
                    }
                    if btn(ui, "Check again").clicked() {
                        recheck = true;
                    }
                });
            });
        if recheck {
            if let Some(s) = self.snap.as_ref() {
                self.why = Some(why::analyse(s, &self.slow, &self.hist));
            }
        }
        if let Some(t) = goto {
            self.open(t);
            self.why = None;
        }
        if !open {
            self.why = None;
        }
    }
}
