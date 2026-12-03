//! Diagnostics - three purpose-built layouts.
//!
//! Beginner:  a friendly health check - verdict, "what to do next", category tiles.
//! Technical: a sortable table of every check with a measured-vs-normal detail pane.
//! Advanced:  an expert console - check browser, evidence + provenance, trend charts,
//!            culprit processes, tunable thresholds, event log and raw report.

use std::collections::HashMap;
use std::time::Instant;

use eframe::egui::{self, vec2, RichText, Ui};

use super::{Ctx, Goto};
use crate::diagnostics::{worst_in, Cat, Check, Metric, Sev, Thresholds};
use crate::icons::{self, Icon};
use crate::level::{self, Level};
use crate::state::History;
use crate::table::{self, Cell, Col, Row};
use crate::theme::*;
use crate::widgets::*;

pub struct LogEntry {
    pub at: String,
    pub title: String,
    pub from: Sev,
    pub to: Sev,
}

pub struct DiagState {
    pub sel: Option<&'static str>,
    pub cat: Option<Cat>,
    pub filter: usize,
    pub sort: (usize, bool),
    pub log: Vec<LogEntry>,
    prev: HashMap<&'static str, Sev>,
    pub th: Thresholds,
    pub msg: Option<(String, Instant)>,
    start: Instant,
    pub raw_open: bool,
    pub jump: bool,
}

impl Default for DiagState {
    fn default() -> Self {
        DiagState { sel: None, cat: None, filter: 0, sort: (0, true), log: vec![], prev: HashMap::new(), th: Thresholds::default(), msg: None, start: Instant::now(), raw_open: false, jump: false }
    }
}

impl DiagState {
    /// Record severity changes between evaluations.
    pub fn observe(&mut self, checks: &[Check]) {
        let t = self.start.elapsed().as_secs();
        for c in checks {
            match self.prev.insert(c.id, c.sev) {
                Some(old) if old != c.sev && t >= 15 => {
                    self.log.insert(0, LogEntry { at: format!("+{}", level::duration(t)), title: c.title.clone(), from: old, to: c.sev });
                    self.log.truncate(40);
                }
                _ => {}
            }
        }
    }
}

fn sev_word_plain(s: Sev) -> &'static str {
    match s {
        Sev::Good => "All good",
        Sev::Note => "Worth knowing",
        Sev::Warn => "Needs a look",
        Sev::Bad => "Needs action",
    }
}

fn actions(ui: &mut Ui, _c: &Ctx, _st: &mut DiagState) {
    if primary(ui, "Open report").on_hover_text(crate::i18n::tr("Creates a clean, printable report, saves it in Downloads and opens it in your browser")).clicked() {
        super::request(ui.ctx(), super::Req::ReportOpen);
    }
    if btn(ui, "Copy summary").on_hover_text(crate::i18n::tr("Copies a tidy plain-text version you can paste into an email or support ticket")).clicked() {
        super::request(ui.ctx(), super::Req::ReportCopy);
    }
    if btn(ui, "Why is my computer slow?").clicked() {
        super::request(ui.ctx(), super::Req::Investigate("slow"));
    }
}

fn toast(ui: &mut Ui, st: &DiagState) {
    if let Some((m, t)) = &st.msg {
        if t.elapsed().as_secs() < 6 {
            ui.label(RichText::new(m).color(c_good()));
        }
    }
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut DiagState, goto: &mut Goto) {
    match c.level {
        Level::Beginner => beginner(ui, c, st, goto),
        Level::Intermediate => technical(ui, c, st, goto),
        Level::Advanced => advanced(ui, c, st, goto),
    }
    ui.add_space(S3);
    changes_card(ui, c, goto);
    // the Nemo desktop's own findings: after the computer's, as a separate card, only on a Nemo desktop
    ui.add_space(S3);
    super::overview::desktop_card(ui, c, goto);
}

// =============================================================== BEGINNER

fn beginner(ui: &mut Ui, c: &Ctx, st: &mut DiagState, goto: &mut Goto) {
    let v = crate::diagnostics::verdict(c.findings);
    let sc = v.score;
    let (word, col) = (v.word, sev_color(v.sev));
    let _w = v.sev;
    let todo: Vec<&Check> = {
        let mut v: Vec<&Check> = c.findings.iter().filter(|x| x.sev >= Sev::Warn).collect();
        v.sort_by(|a, b| b.sev.cmp(&a.sev));
        v.into_iter().take(3).collect()
    };

    card(ui, |ui| {
        ui.horizontal(|ui| {
            gauge(ui, sc as f32 / 100.0, col, word, "health", 118.0);
            ui.add_space(S4);
            ui.vertical(|ui| {
                ui.add_space(S2);
                ui.add(egui::Label::new(RichText::new(crate::i18n::tr(v.head)).size(22.0).strong()).wrap());
                ui.add(egui::Label::new(RichText::new(match todo.len() {
                    0 => "We checked your speed, memory, storage, battery, internet and more. Nothing needs your attention.".to_string(),
                    1 => "We checked everything. There is 1 thing worth doing - it is listed below.".to_string(),
                    n => format!("We checked everything. There are {} things worth doing - they are listed below, most important first.", n),
                }).color(c_dim()).size(15.0)).wrap());
                ui.add_space(S2);
                ui.horizontal_wrapped(|ui| {
                    actions(ui, c, st);
                    toast(ui, st);
                });
            });
        });
    });
    ui.add_space(S3);

    // ---- what to do next
    card(ui, |ui| {
        section(ui, Icon::Note, "What to do next");
        if todo.is_empty() {
            ui.horizontal(|ui| {
                status_icon(ui, Sev::Good, 22.0);
                ui.label(RichText::new(crate::i18n::tr("Nothing right now. Come back any time - this page updates by itself.")).size(15.0));
            });
        }
        for (i, ch) in todo.iter().enumerate() {
            ui.add_space(S1);
            egui::Frame::new().fill(c_inset()).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 13.0, sev_color(ch.sev).linear_multiply(0.25));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, (i + 1).to_string(), egui::FontId::proportional(14.0), sev_color(ch.sev));
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(crate::i18n::tn(&ch.title)).size(16.0).strong());
                            status_chip(ui, ch.sev, sev_word_plain(ch.sev));
                        });
                        ui.add(egui::Label::new(RichText::new(crate::i18n::tn(&ch.b)).color(c_text())).wrap());
                        if !ch.steps.is_empty() {
                            ui.add_space(S1);
                            for (n, s) in ch.steps.iter().enumerate() {
                                ui.label(format!("{}.  {}", n + 1, s));
                            }
                        }
                        if let Some(t) = ch.tab {
                            ui.add_space(S1);
                            super::show_me(ui, format!("Show me in {}", t.name()), false, t, ch.target.as_ref(), &ch.title, goto);
                        }
                    });
                });
            });
        }
    });
    ui.add_space(S3);

    // ---- category tiles
    if let Some(cat) = st.cat {
        // the answer opens right here, above the tiles, and the page scrolls to it: a click must visibly do something
        if st.jump {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
            st.jump = false;
        }
        card(ui, |ui| {
            section(ui, cat.icon(), &format!("{}: what we found", cat.plain()));
            for ch in c.findings.iter().filter(|x| x.cat == cat) {
                ui.horizontal(|ui| {
                    status_icon(ui, ch.sev, 18.0);
                    ui.label(RichText::new(crate::i18n::tn(&ch.title)).strong());
                });
                ui.add(egui::Label::new(RichText::new(crate::i18n::tn(&ch.b)).color(c_dim())).wrap());
                if ch.sev != Sev::Good {
                    for step in ch.steps.iter().take(3) {
                        ui.add(egui::Label::new(format!("   \u{2022}  {}", crate::i18n::tr(step))).wrap());
                    }
                    if let Some(t) = ch.tab {
                        super::show_me(ui, format!("Show me in {}", t.name()), true, t, ch.target.as_ref(), &ch.title, goto);
                    }
                }
                ui.add_space(S2);
            }
            if small_btn(ui, "Close").clicked() {
                st.cat = None;
            }
        });
        ui.add_space(S3);
    }
    ui.label(RichText::new(crate::i18n::tr("Everything we checked")).size(16.0).strong());
    ui.add_space(S1);
    // as many tiles per row as fit (about 200 points each): a narrow window gets two or one
    let per = ((ui.available_width() / 200.0).floor() as usize).clamp(1, 3);
    for row in Cat::ALL.chunks(per) {
        columns(ui, row.len(), |cols| {
            for (i, cat) in row.iter().enumerate() {
                tile(&mut cols[i], c, st, *cat);
            }
        });
        ui.add_space(S2);
    }
}

fn tile(ui: &mut Ui, c: &Ctx, st: &mut DiagState, cat: Cat) {
    let sev = worst_in(c.findings, cat);
    let selected = st.cat == Some(cat);
    egui::Frame::new()
        .fill(c_card())
        .stroke(egui::Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, if selected { c_accent() } else { c_border() }))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(112.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, cat.icon(), c_dim());
                ui.label(RichText::new(cat.plain()).size(16.0).strong());
            });
            ui.add_space(S1);
            status_chip(ui, sev, sev_word_plain(sev));
            ui.add_space(S1);
            let worst_first = {
                let mut v: Vec<&Check> = c.findings.iter().filter(|x| x.cat == cat).collect();
                v.sort_by(|a, b| b.sev.cmp(&a.sev));
                v
            };
            for ch in worst_first.iter().take(2) {
                ui.add(egui::Label::new(RichText::new(crate::i18n::tn(&ch.short)).color(c_dim()).size(13.0)).wrap());
            }
            ui.add_space(S1);
            if small_btn(ui, if selected { "Close" } else { "What was found" }).clicked() {
                st.cat = if selected { None } else { Some(cat) };
                st.jump = st.cat.is_some();
            }
        });
}

// =============================================================== TECHNICAL

/// "What changed since yesterday?": apps and services that start with the computer, services that failed or recovered, and how memory behaved
fn changes_card(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    use nemo_monitor_core::changes::Change;
    let v = c.changes;
    card(ui, |ui| {
        section(ui, crate::icons::Icon::History, &crate::i18n::tr("What changed since yesterday?"));
        let mut startup_side = false;
        for ch in &v.items {
            let (sev, text) = match ch {
                Change::StartupAdded(s) => { startup_side = true; (Sev::Note, crate::i18n::trf("Now starts with your computer: {}", &[s])) }
                Change::StartupRemoved(s) => { startup_side = true; (Sev::Good, crate::i18n::trf("No longer starts with your computer: {}", &[s])) }
                Change::ServiceFailed(s) => { startup_side = true; (Sev::Warn, crate::i18n::trf("Stopped working since yesterday: {}", &[s])) }
                Change::ServiceRecovered(s) => { startup_side = true; (Sev::Good, crate::i18n::trf("Working again: {}", &[s])) }
                Change::Memory { used_now, used_before, waiting_now, waiting_before } => {
                    let waits = match (waiting_now, waiting_before) {
                        (Some(n), Some(b)) if *n >= 5.0 && *b < 2.0 => Some(Sev::Warn),
                        (Some(n), Some(b)) if *b >= 5.0 && *n < 2.0 => Some(Sev::Good),
                        _ => None,
                    };
                    let t = crate::i18n::trf("Memory was {}% full on average over the last day, against {}% the day before.", &[&format!("{used_now:.0}"), &format!("{used_before:.0}")]);
                    let t = match waits { Some(Sev::Warn) => format!("{t} {}", crate::i18n::tr("Programs also waited for memory much more often.")), Some(_) => format!("{t} {}", crate::i18n::tr("Programs waited for memory much less often.")), None => t };
                    (waits.unwrap_or(if used_now > used_before { Sev::Note } else { Sev::Good }), t)
                }
            };
            ui.horizontal_wrapped(|ui| {
                status_icon(ui, sev, 16.0);
                ui.add(egui::Label::new(text).wrap());
            });
        }
        if v.items.is_empty() {
            if v.compared {
                dim(ui, tr_("Nothing changed: the same apps and services start with your computer, none has newly failed, and memory behaved the same."));
            } else if v.noting {
                dim(ui, tr_("The first comparison comes tomorrow: once a day the monitor keeps a note of the names of what starts with your computer and of failed services (nothing else)."));
            } else {
                dim(ui, tr_("To compare with yesterday, start recording in History: it keeps a daily note of the names of what starts with your computer and of failed services. Memory is compared as soon as there are two days of readings."));
            }
        }
        if startup_side && small_btn(ui, "Open Startup & Services").clicked() {
            *goto = Some(crate::state::Tab::Startup);
        }
    });
}

fn tr_(s: &str) -> String {
    crate::i18n::tr(s).to_string()
}

fn sev_rank(s: Sev) -> u8 {
    s as u8
}

fn technical(ui: &mut Ui, c: &Ctx, st: &mut DiagState, goto: &mut Goto) {
    let sc = crate::diagnostics::verdict(c.findings).score;
    let count = |s: Sev| c.findings.iter().filter(|x| x.sev == s).count();

    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            stat(ui, "Health score", &format!("{} / 100", sc), sev_color(crate::diagnostics::verdict(c.findings).sev));
            ui.add_space(S5);
            for (s, n) in [(Sev::Bad, count(Sev::Bad)), (Sev::Warn, count(Sev::Warn)), (Sev::Note, count(Sev::Note)), (Sev::Good, count(Sev::Good))] {
                ui.vertical(|ui| {
                    small_caps(ui, s.label());
                    ui.horizontal(|ui| {
                        status_icon(ui, s, 18.0);
                        ui.label(RichText::new(n.to_string()).size(20.0).strong());
                    });
                });
                ui.add_space(S3);
            }
        });
        ui.add_space(S1);
        ui.horizontal_wrapped(|ui| actions(ui, c, st));
        toast(ui, st);
        ui.add_space(S1);
        ui.horizontal(|ui| {
            dim(ui, "Show:");
            if let Some(i) = chips(ui, &["All checks", "Attention and problems", "Problems only"], st.filter, c_info()) {
                st.filter = i;
            }
        });
    });
    ui.add_space(S3);

    let mut list: Vec<&Check> = c
        .findings
        .iter()
        .filter(|x| match st.filter {
            1 => x.sev >= Sev::Warn,
            2 => x.sev == Sev::Bad,
            _ => true,
        })
        .collect();
    list.sort_by(|a, b| {
        let o = match st.sort.0 {
            1 => a.cat.name().cmp(b.cat.name()),
            2 => a.title.cmp(&b.title),
            _ => sev_rank(a.sev).cmp(&sev_rank(b.sev)),
        };
        if st.sort.1 { o.reverse() } else { o }
    });
    if st.sel.is_none() || !list.iter().any(|x| Some(x.id) == st.sel) {
        st.sel = list.first().map(|x| x.id);
    }

    let cols = [
        Col { title: "Status", width: 120.0, right: false, help: "Severity of the finding." },
        Col { title: "Area", width: 100.0, right: false, help: "Which part of the computer it concerns." },
        Col { title: "Check", width: 0.0, right: false, help: "What was examined." },
        Col { title: "Measured", width: 130.0, right: false, help: "The value we read just now." },
        Col { title: "Normal", width: 140.0, right: false, help: "The range we consider healthy." },
    ];
    let rows: Vec<Row> = list
        .iter()
        .enumerate()
        .map(|(i, x)| Row {
            check: None, id: i as u64,
            cells: vec![
                Cell::C(format!("{}  {}", match x.sev { Sev::Good => "OK", Sev::Note => "i", Sev::Warn => "!", Sev::Bad => "x" }, x.sev.label()), sev_color(x.sev)),
                Cell::C(x.cat.name().to_string(), c_dim()),
                Cell::T(crate::i18n::tr(&x.title).to_string()),
                Cell::T(x.measured.clone()),
                Cell::C(x.normal.clone(), c_dim()),
            ],
        })
        .collect();
    let sel_idx = list.iter().position(|x| Some(x.id) == st.sel).map(|i| i as u64);

    let (sort_now, sel_now) = (st.sort, sel_idx);
    let mut out_sort: Option<usize> = None;
    let mut out_click: Option<u64> = None;
    let selected_id = st.sel;
    split(
        ui,
        420.0,
        320.0,
        true,
        |ui, _w, h| {
            let out = table::table(ui, &cols, &rows, sel_now, sort_now, (h - 36.0).max(240.0));
            out_sort = out.sort_col;
            out_click = out.clicked;
        },
        |ui, _w| {
            {
                let Some(ch) = list.iter().find(|x| Some(x.id) == selected_id) else {
                    card(ui, |ui| dim(ui, "No checks match this filter."));
                    return;
                };
                card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        status_chip(ui, ch.sev, ch.sev.label());
                        pill(ui, ch.cat.name(), c_dim());
                    });
                    ui.add_space(S1);
                    ui.label(RichText::new(crate::i18n::tn(&ch.title)).size(18.0).strong());
                    ui.add_space(S1);
                    explain(ui, Level::Intermediate, &ch.b, &ch.i, &ch.a);
                    ui.add_space(S2);
                    if let Some((v, w, b)) = ch.bar {
                        small_caps(ui, "Measured against limits");
                        threshold_bar(ui, v, w, b, 10.0);
                        ui.horizontal(|ui| {
                            ui.label(mono(&ch.measured).strong());
                            dim(ui, format!("normal: {}", ch.normal));
                        });
                        ui.add_space(S2);
                    }
                    small_caps(ui, "Readings");
                    for e in &ch.evidence {
                        kv(ui, &format!("{}:", e.label), &if e.limit == "-" || e.limit.is_empty() { e.value.clone() } else { format!("{}   (limit {})", e.value, e.limit) });
                    }
                    if !ch.offenders.is_empty() {
                        ui.add_space(S2);
                        small_caps(ui, "Biggest contributors");
                        for (n, v) in &ch.offenders {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(n).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(mono(v));
                                });
                            });
                        }
                    }
                    if !ch.steps.is_empty() {
                        ui.add_space(S2);
                        small_caps(ui, "Suggested steps");
                        for (n, s) in ch.steps.iter().enumerate() {
                            ui.add(egui::Label::new(format!("{}. {}", n + 1, crate::i18n::tr(s))).wrap());
                        }
                    }
                    if let Some(t) = ch.tab {
                        ui.add_space(S2);
                        super::show_me(ui, format!("Show me in {}", t.name()), false, t, ch.target.as_ref(), &ch.title, goto);
                    }
                });
            }
        },
    );
    if let Some(col) = out_sort {
        if st.sort.0 == col { st.sort.1 = !st.sort.1 } else { st.sort = (col, col == 0) }
    }
    if let Some(i) = out_click {
        st.sel = list.get(i as usize).map(|x| x.id);
    }
}

// =============================================================== ADVANCED

fn metric_chart(ui: &mut Ui, c: &Ctx, m: Metric) {
    let w = 120;
    match m {
        Metric::Cpu => {
            line_chart(ui, &[Series { data: &c.hist.cpu, color: c_accent(), name: "CPU %" }], 100.0, 150.0, w, &|v| format!("{:.0}%", v));
            stats_row(ui, &c.hist.cpu, 300, &|v| format!("{:.1}%", v));
        }
        Metric::Load => {
            let mx = (c.snap.cores.len() as f32 * 2.0).max(History::max_of(&c.hist.load1, 1.0));
            line_chart(ui, &[Series { data: &c.hist.load1, color: c_violet(), name: "load (1 min)" }], mx, 150.0, w, &|v| format!("{:.1}", v));
            stats_row(ui, &c.hist.load1, 300, &|v| format!("{:.2}", v));
        }
        Metric::Mem => {
            line_chart(ui, &[Series { data: &c.hist.mem, color: c_violet(), name: "RAM used %" }], 100.0, 150.0, w, &|v| format!("{:.0}%", v));
            stats_row(ui, &c.hist.mem, 300, &|v| format!("{:.1}%", v));
        }
        Metric::DiskWrite => {
            let mx = History::max_of(&c.hist.disk_w, 1e6).max(History::max_of(&c.hist.disk_r, 1e6)) * 1.1;
            line_chart(ui, &[Series { data: &c.hist.disk_w, color: c_good(), name: "write" }, Series { data: &c.hist.disk_r, color: c_info(), name: "read" }], mx, 150.0, w, &|v| level::rate(v as u64));
            stats_row(ui, &c.hist.disk_w, 300, &|v| level::rate(v as u64));
        }
        Metric::NetRx => {
            let mx = History::max_of(&c.hist.net_rx, 5e4).max(History::max_of(&c.hist.net_tx, 5e4)) * 1.1;
            line_chart(ui, &[Series { data: &c.hist.net_rx, color: c_info(), name: "down" }, Series { data: &c.hist.net_tx, color: c_good(), name: "up" }], mx, 150.0, w, &|v| level::bits_rate(v as u64));
            stats_row(ui, &c.hist.net_rx, 300, &|v| level::bits_rate(v as u64));
        }
    }
}

fn advanced(ui: &mut Ui, c: &Ctx, st: &mut DiagState, goto: &mut Goto) {
    let sc = crate::diagnostics::verdict(c.findings).score;
    let count = |s: Sev| c.findings.iter().filter(|x| x.sev == s).count();
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            stat(ui, "Score", &format!("{}", sc), sev_color(crate::diagnostics::verdict(c.findings).sev));
            ui.add_space(S4);
            stat(ui, "Checks", &c.findings.len().to_string(), c_text());
            ui.add_space(S4);
            stat(ui, "Problems", &count(Sev::Bad).to_string(), if count(Sev::Bad) > 0 { c_bad() } else { c_dim() });
            ui.add_space(S4);
            stat(ui, "Attention", &count(Sev::Warn).to_string(), if count(Sev::Warn) > 0 { c_warn() } else { c_dim() });
            ui.add_space(S4);
            stat(ui, "Notes", &count(Sev::Note).to_string(), c_info());
            ui.add_space(S4);
            stat(ui, "Sample", &format!("{} s history", c.hist.cpu.len()), c_text());
        });
        ui.add_space(S1);
        ui.horizontal_wrapped(|ui| actions(ui, c, st));
        toast(ui, st);
    });
    ui.add_space(S3);
    if st.sel.is_none() {
        st.sel = c.findings.iter().find(|x| x.sev >= Sev::Warn).or_else(|| c.findings.first()).map(|x| x.id);
    }

    let avail = ui.available_width();
    // three panes side by side when there is room, one under the other when there is not
    let narrow = avail < 940.0;
    let lw = if narrow { avail } else { 250.0 };
    let rw = if narrow { avail } else { 300.0_f32.min(avail * 0.28) };
    let cw = if narrow { avail } else { (avail - lw - rw - 2.0 * S3).max(360.0) };
    let lay = if narrow { egui::Layout::top_down(egui::Align::LEFT) } else { egui::Layout::left_to_right(egui::Align::Min) };
    ui.with_layout(lay, |ui| {
        // ---------------- left: check browser
        ui.allocate_ui_with_layout(vec2(lw, 100.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_width(lw);
            card(ui, |ui| {
                small_caps(ui, "Checks by area");
                for cat in Cat::ALL {
                    ui.add_space(S1);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                        icons::paint(ui.painter(), r, cat.icon(), c_dim());
                        ui.label(RichText::new(cat.name()).strong());
                    });
                    for ch in c.findings.iter().filter(|x| x.cat == cat) {
                        let on = st.sel == Some(ch.id);
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), egui::Sense::click());
                        if on {
                            ui.painter().rect_filled(rect, egui::CornerRadius::same(6), c_accent().linear_multiply(0.22));
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, egui::CornerRadius::same(6), c_raised());
                        }
                        icons::square(ui.painter(), rect.left_center() + vec2(14.0, 0.0), 14.0, sev_icon(ch.sev), sev_color(ch.sev));
                        let p = ui.painter().with_clip_rect(rect);
                        p.text(rect.left_center() + vec2(28.0, 0.0), egui::Align2::LEFT_CENTER, &ch.title, egui::FontId::proportional(12.5), if on { c_text() } else { c_dim() });
                        let spoken = format!("{}: {}", ch.sev.label(), ch.title);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, spoken.clone()));
                        crate::widgets::focus_ring(ui, &resp, rect);
                        if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                            st.sel = Some(ch.id);
                        }
                    }
                }
            });
        });
        // ---------------- centre: evidence
        ui.allocate_ui_with_layout(vec2(cw, 100.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_width(cw);
            let Some(ch) = c.findings.iter().find(|x| Some(x.id) == st.sel) else { return };
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    status_chip(ui, ch.sev, ch.sev.label());
                    pill(ui, ch.cat.name(), c_dim());
                    pill(ui, ch.id, c_faint());
                });
                ui.label(RichText::new(crate::i18n::tn(&ch.title)).size(20.0).strong());
                ui.add_space(S1);
                ui.add(egui::Label::new(RichText::new(crate::i18n::tn(&ch.a)).color(c_text())).wrap());
                ui.add_space(S3);
                small_caps(ui, "Evidence and provenance");
                egui::Grid::new("evidence").num_columns(4).spacing([S4, 5.0]).striped(false).show(ui, |ui| {
                    for h in ["Metric", "Value", "Limit", "Source"] {
                        ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
                    }
                    ui.end_row();
                    for e in &ch.evidence {
                        ui.label(crate::i18n::tr(&e.label));
                        ui.label(mono(&e.value).strong());
                        ui.label(mono(&e.limit).color(c_dim()));
                        ui.label(RichText::new(e.source).size(12.0).color(c_faint()));
                        ui.end_row();
                    }
                });
                if let Some((v, w, b)) = ch.bar {
                    ui.add_space(S2);
                    threshold_bar(ui, v, w, b, 10.0);
                    dim(ui, "Bar: current value. Amber tick = warning limit, red tick = critical limit.");
                }
                if let Some(m) = ch.metric {
                    ui.add_space(S3);
                    small_caps(ui, "Trend");
                    metric_chart(ui, c, m);
                }
                if !ch.offenders.is_empty() {
                    ui.add_space(S3);
                    small_caps(ui, "Contributors");
                    egui::Grid::new("offenders").num_columns(2).spacing([S5, 4.0]).show(ui, |ui| {
                        for (n, v) in &ch.offenders {
                            ui.label(n);
                            ui.label(mono(v));
                            ui.end_row();
                        }
                    });
                }
                if !ch.steps.is_empty() {
                    ui.add_space(S3);
                    small_caps(ui, "Remediation");
                    for (n, s) in ch.steps.iter().enumerate() {
                        ui.add(egui::Label::new(format!("{}. {}", n + 1, crate::i18n::tr(s))).wrap());
                    }
                }
                if let Some(t) = ch.tab {
                    ui.add_space(S2);
                    super::show_me(ui, format!("Show me in {}", t.name()), false, t, ch.target.as_ref(), &ch.title, goto);
                }
            });
        });
        // ---------------- right: thresholds + log
        ui.allocate_ui_with_layout(vec2(rw, 100.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_width(rw);
            card(ui, |ui| {
                small_caps(ui, "Thresholds");
                dim(ui, "Change a limit and every check re-evaluates immediately.");
                ui.add_space(S1);
                let th = &mut st.th;
                egui::Grid::new("thr").num_columns(2).spacing([S3, 6.0]).show(ui, |ui| {
                    let drag = |ui: &mut Ui, label: &str, v: &mut f32, lo: f32, hi: f32, suffix: &str| {
                        ui.label(label);
                        ui.add(egui::DragValue::new(v).range(lo..=hi).speed(0.5).suffix(suffix));
                        ui.end_row();
                    };
                    drag(ui, "CPU warn", &mut th.cpu_warn, 10.0, 99.0, " %");
                    drag(ui, "CPU critical", &mut th.cpu_bad, 20.0, 100.0, " %");
                    drag(ui, "RAM warn", &mut th.mem_warn, 30.0, 99.0, " %");
                    drag(ui, "RAM critical", &mut th.mem_bad, 40.0, 100.0, " %");
                    drag(ui, "Free space warn", &mut th.free_warn, 2.0, 60.0, " %");
                    drag(ui, "Free space crit.", &mut th.free_bad, 1.0, 40.0, " %");
                    drag(ui, "Swap warn", &mut th.swap_warn_gb, 0.1, 32.0, " GB");
                    drag(ui, "Load warn", &mut th.load_warn, 0.2, 8.0, " /core");
                    drag(ui, "Load critical", &mut th.load_bad, 0.5, 16.0, " /core");
                });
                if small_btn(ui, "Reset to defaults").clicked() {
                    st.th = Thresholds::default();
                }
            });
            ui.add_space(S3);
            card(ui, |ui| {
                small_caps(ui, "Event log (this session)");
                if st.log.is_empty() {
                    dim(ui, "No status changes yet. Entries appear when a check moves between Good / Note / Attention / Problem.");
                }
                egui::ScrollArea::vertical().max_height(220.0).id_salt("diaglog").show(ui, |ui| {
                    for e in st.log.iter().take(20) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(mono(&e.at).color(c_faint()));
                            status_icon(ui, e.from, 13.0);
                            ui.label(RichText::new(crate::i18n::tr(">")).color(c_faint()));
                            status_icon(ui, e.to, 13.0);
                            ui.label(RichText::new(&e.title).size(12.5));
                        });
                    }
                });
            });
        });
    });
    ui.add_space(S3);
    card(ui, |ui| {
        let r = egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("Plain-text report preview")).strong()).default_open(st.raw_open).show(ui, |ui| {
            let usage = c.usage.recent(7);
            let text = crate::report::text(&crate::report::Input { snap: c.snap, slow: c.slow, checks: c.findings, level: c.level, why: None, usage: &usage, cleanup: None, crashes: &c.slow.crashes });
            inset(ui, |ui| {
                egui::ScrollArea::vertical().max_height(260.0).id_salt("rawrep").show(ui, |ui| {
                    ui.add(egui::Label::new(mono(text)).wrap());
                });
            });
        });
        st.raw_open = r.body_returned.is_some();
    });
}
