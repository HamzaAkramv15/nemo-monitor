//! Overview: one page, three different layouts.
//!
//! Beginner  - verdict + big friendly tiles + a to-do list.
//! Technical - verdict strip, metric tiles with sparklines, top users, findings.
//! Advanced  - instrument wall: four live charts with statistics, load, ranked tables, system facts.

use eframe::egui::{self, vec2, Color32, RichText, Ui};

use super::{Ctx, Goto};
use crate::data::ProcInfo;
use crate::diagnostics::{worst, Sev};
use crate::icons::Icon;
use crate::level::{self, Level};
use crate::state::{History, Tab};
use crate::theme::*;
use crate::widgets::*;

/// the desktop's own health in one line, on top of the overview: the same sentence as the Health page, and a way in
/// an application name that opens it in Processes
fn app_link(ui: &mut Ui, name: &str, goto: &mut Goto) {
    let r = ui.add(egui::Label::new(RichText::new(name).strong()).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Show in Processes"));
    if r.clicked() {
        super::select_app(ui.ctx(), name);
        *goto = Some(Tab::Processes);
    }
}

/// Is a Nemo desktop what this person is running? The shell has to answer the health question AND be running in this session: a computer that merely has the files
/// installed, or another desktop, gets none of the Nemo desktop's findings (they would be about something it does not have).
pub fn nemo_desktop_present(c: &Ctx) -> bool {
    let answers = c.health.is_some_and(|f| !matches!(f.health, Err(crate::nemo::Problem::NoNemo)));
    answers && c.snap.procs.iter().any(|p| p.name == "nemo-shell")
}

/// the first sentence of an explanation: a beginner needs what is the matter, not the command that fixes it
pub fn first_sentence(s: &str) -> String {
    let t = s.trim();
    let mut end = t.len();
    for (i, _) in t.match_indices(|c| c == '.' || c == '!' || c == '?') {
        let rest = &t[i + 1..];
        if rest.is_empty() || rest.starts_with(' ') {
            end = i + 1;
            break;
        }
    }
    t[..end].to_string()
}

/// The Nemo desktop's own findings, kept apart from the computer's verdict: a separate card, below it, only on a Nemo desktop, in plain words. What the desktop says is
/// shown (what is the matter and why, in its own sentence), never just a command to run.
pub fn desktop_card(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    if !nemo_desktop_present(c) {
        return;
    }
    let Some(f) = c.health else { return };
    let Ok(h) = &f.health else { return };
    card(ui, |ui| {
        section(ui, Icon::Health, &crate::i18n::tr("Your Nemo desktop"));
        if h.findings.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("The desktop reports nothing to fix.")).color(c_good()));
            return;
        }
        let take = if c.level == Level::Beginner { 1 } else { 3 };
        for fi in h.findings.iter().take(take) {
            ui.horizontal_wrapped(|ui| {
                let sev = match fi.sev {
                    crate::nemo::Sev::Error => Sev::Bad,
                    crate::nemo::Sev::Warning => Sev::Warn,
                    _ => Sev::Note,
                };
                status_icon(ui, sev, 16.0);
                ui.label(RichText::new(&fi.what).strong());
            });
            let why = if c.level == Level::Beginner { first_sentence(&fi.why) } else { fi.why.clone() };
            if !why.is_empty() {
                ui.add(egui::Label::new(RichText::new(why).color(c_dim())).wrap());
            }
            ui.add_space(S1);
        }
        if h.findings.len() > take {
            dim(ui, crate::i18n::trf("and {} more", &[&(h.findings.len() - take).to_string()]));
        }
        if small_btn(ui, "See details and what to do").clicked() {
            *goto = Some(Tab::Health);
        }
    });
    ui.add_space(S3);
}

/// Heat, power and waiting-for-memory from the machine's own sensors. Technical shows the numbers with units; advanced adds the id and where each comes from and keeps
/// readings that are missing (with the reason) in the list; beginner does not show this card at all.
fn sensors_card(ui: &mut Ui, c: &Ctx) {
    use nemo_monitor_core::metric::State;
    let want: &[&str] = if c.level == Level::Advanced { &["temp.", "fan.", "bat.power_w", "bat.percent", "bat.status", "cpu.power", "cpu.throttle", "mem.psi", "platform.profile", "gpu."] } else { &["bat.power_w", "mem.psi.some.avg10", "cpu.throttle.count"] };
    let mut rows: Vec<&nemo_monitor_core::metric::Metric> = c.env.latest.iter().filter(|m| want.iter().any(|w| m.id.starts_with(w))).collect();
    let pkg = nemo_monitor_core::collect::sensors::cpu_package(&c.env.latest);
    if c.level != Level::Advanced {
        if let Some(p) = pkg {
            rows.insert(0, p);
        }
        rows.retain(|m| m.is_ok());
    }
    if rows.is_empty() {
        return;
    }
    card(ui, |ui| {
        section(ui, Icon::Cpu, if c.level == Level::Advanced { "Sensors and sources" } else { "Heat and power" });
        for m in rows.iter().take(if c.level == Level::Advanced { 40 } else { 5 }) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&m.label).color(c_dim()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let col = match &m.state { State::Ok => c_text(), State::Stale => c_warn(), _ => c_dim() };
                    ui.label(RichText::new(m.shown()).color(col).strong());
                    if c.level == Level::Advanced {
                        ui.label(mono(format!("{} · {}", m.id, m.source)));
                    }
                });
            });
        }
        if c.level == Level::Advanced {
            dim(ui, "A reading with no value shows why. Zero is never used for \"cannot read\".");
        }
    });
    ui.add_space(S3);
}

pub fn show(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    match c.level {
        Level::Beginner => beginner(ui, c, goto),
        Level::Intermediate => {
            technical(ui, c, goto);
            sensors_card(ui, c);
        }
        Level::Advanced => {
            advanced(ui, c, goto);
            sensors_card(ui, c);
        }
    }
}

/// "about 7 GB" with the "about" in the current language
fn words_bytes(n: u64) -> String {
    crate::i18n::tr_about(&level::bytes_words(n))
}

fn mem_pct(c: &Ctx) -> f32 {
    if c.snap.mem_total > 0 { c.snap.mem_used as f32 * 100.0 / c.snap.mem_total as f32 } else { 0.0 }
}

fn root_disk<'a>(c: &Ctx<'a>) -> Option<&'a crate::data::DiskInfo> {
    c.snap.disks.iter().find(|d| d.mount == "/").or_else(|| c.snap.disks.first())
}

fn top<'a>(c: &'a Ctx, n: usize, key: impl Fn(&ProcInfo) -> f64) -> Vec<(String, f64, u32)> {
    let mut by: std::collections::HashMap<String, (f64, u32)> = std::collections::HashMap::new();
    for p in &c.snap.procs {
        let e = by.entry(p.app.clone()).or_insert((0.0, p.pid));
        e.0 += key(p);
    }
    let mut v: Vec<(String, f64, u32)> = by.into_iter().map(|(k, (v, pid))| (k, v, pid)).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(n);
    v
}

// ================================================================ BEGINNER

fn beginner(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    let s = c.snap;
    let v = crate::diagnostics::verdict(c.findings);
    let sub_text = super::verdict_sub(&v);
    let (w, sc) = (v.sev, v.score);
    let (col, head, sub) = (match w { Sev::Good => c_good(), Sev::Note => c_info(), Sev::Warn => c_warn(), Sev::Bad => c_bad() }, crate::i18n::tr(v.head), sub_text.as_str());
    card(ui, |ui| {
        ui.horizontal(|ui| {
            gauge(ui, sc as f32 / 100.0, col, &format!("{}", sc), "out of 100", 104.0);
            ui.add_space(S4);
            ui.vertical(|ui| {
                ui.add_space(S2);
                ui.horizontal(|ui| {
                    status_icon(ui, w, 26.0);
                    ui.add(egui::Label::new(RichText::new(head).size(if ui.available_width() < 420.0 { 20.0 } else { 26.0 }).strong()).wrap());
                });
                ui.add(egui::Label::new(RichText::new(sub).size(15.0).color(c_dim())).wrap());
                ui.add_space(S2);
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Why is my computer slow?").clicked() {
                        crate::ui::request(ui.ctx(), crate::ui::Req::Investigate("slow"));
                    }
                    if btn(ui, "Open the full check-up").clicked() {
                        *goto = Some(Tab::Diagnostics);
                    }
                });
            });
        });
    });
    ui.add_space(S3);
    desktop_card(ui, c, goto);

    let words = |frac: f32, lo: &'static str, mid: &'static str, hi: &'static str| if frac < 0.4 { lo } else if frac < 0.8 { mid } else { hi };
    let disk = root_disk(c);
    let disk_used = disk.map(|d| 100.0 - d.avail as f32 * 100.0 / d.total.max(1) as f32).unwrap_or(0.0);
    let cpu = s.cpu_total;
    let mp = mem_pct(c);

    let tile = |ui: &mut Ui, icon: Icon, name: &str, frac: f32, col: Color32, big: &str, line: String, tab: Tab, inv: &'static str, goto: &mut Goto| {
        card(ui, |ui| {
            ui.set_min_height(138.0);
            section(ui, icon, name);
            ui.horizontal(|ui| {
                gauge(ui, frac, col, big, "", 84.0);
                ui.vertical(|ui| {
                    ui.add_space(S2);
                    ui.add(egui::Label::new(RichText::new(line).size(15.0)).wrap());
                });
            });
            ui.horizontal_wrapped(|ui| {
                if small_btn(ui, "See more").clicked() {
                    *goto = Some(tab);
                }
                if small_btn(ui, "Why?").clicked() {
                    crate::ui::request(ui.ctx(), crate::ui::Req::Investigate(inv));
                }
            });
        });
    };
    columns(ui, 2, |cols| {
        tile(&mut cols[0], Icon::Cpu, "Speed", cpu / 100.0, load_color(cpu, 60.0, 85.0), super::load_word_cap(cpu), crate::i18n::trf("The processor is {}: it is using {} of its power.", &[crate::i18n::tr(super::load_word(cpu).0), &format!("{:.0}%", cpu)]), Tab::Performance, "slow", goto);
        tile(&mut cols[1], Icon::Memory, "Memory", mp / 100.0, super::memory_color(c), if super::memory_verdict(c).sev >= nemo_monitor_core::diagnostics::Sev::Warn { "Short" } else if mp >= 70.0 { "Filling" } else { "Roomy" }, crate::i18n::trf("{} of {} is in use. Memory the system keeps to work faster does not count as used.", &[&words_bytes(s.mem_used), &words_bytes(s.mem_total)]), Tab::Memory, "memory", goto);
    });
    ui.add_space(S2);
    columns(ui, 2, |cols| {
        let free = disk.map(|d| level::bytes_words(d.avail)).unwrap_or_default();
        tile(&mut cols[0], Icon::Storage, "Storage", disk_used / 100.0, load_color(disk_used, 82.0, 92.0), words(disk_used / 100.0, "Plenty", "Filling", "Nearly full"), crate::i18n::trf("{} still free on your drive.", &[&crate::i18n::tr_about(&free)]), Tab::Storage, "disk", goto);
        let up = s.net_rx_bps + s.net_tx_bps;
        tile(&mut cols[1], Icon::Network, "Internet", (up as f32 / 5e6).min(1.0), c_info(), if up > 100_000 { "Active" } else { "Quiet" }, if up > 100_000 { crate::i18n::trf("Downloading {}.", &[&level::rate(s.net_rx_bps)]) } else { crate::i18n::tr("Hardly any internet traffic right now.").to_string() }, Tab::Network, "network", goto);
    });
    ui.add_space(S3);

    columns(ui, 2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Processes, "Who is working hardest?");
            let n = s.cores.len().max(1) as f64;
            for (name, v, _) in top(c, 3, |p| p.cpu as f64) {
                ui.horizontal(|ui| {
                    let val = { let w = super::load_word((v / n) as f32).0; if v / n < 1.0 { crate::i18n::tr(w).to_string() } else { format!("{} · {:.0}%", crate::i18n::tr(w), v / n) } };
                    // the value keeps its room on the right, the name takes what is left and is cut with … instead of running over it
                    let right = ui.painter().layout_no_wrap(val.clone(), egui::FontId::proportional(13.0), c_text()).size().x + 8.0;
                    let room = (ui.available_width() - right).max(40.0);
                    let r = ui.add_sized([room, 18.0], egui::Label::new(RichText::new(&name)).truncate().sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Show in Processes"));
                    if r.clicked() {
                        super::select_app(ui.ctx(), &name);
                        *goto = Some(Tab::Processes);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(val);
                    });
                });
            }
            ui.add_space(S1);
            if small_btn(ui, "See every app").clicked() {
                *goto = Some(Tab::Processes);
            }
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::System, "About this computer");
            let hw = &c.slow.hardware;
            kv(ui, "Model", &if hw.model_name.is_empty() { s.host.clone() } else { hw.model_name.clone() });
            kv(ui, "Brain", &if hw.chip.is_empty() { s.cpu_brand.clone() } else { hw.chip.clone() });
            kv(ui, "Memory", &level::bytes_words(s.mem_total));
            kv(ui, "Switched on for", &level::duration_words(s.uptime));
        });
    });
}

// ================================================================ TECHNICAL

fn metric_tile(ui: &mut Ui, icon: Icon, inv: &'static str, name: &str, big: String, sub: String, col: Color32, data: &std::collections::VecDeque<f32>, max: f32, tab: Tab, goto: &mut Goto) {
    card(ui, |ui| {
        section(ui, icon, name);
        ui.label(RichText::new(big).size(28.0).strong().color(col));
        ui.label(RichText::new(sub).size(12.5).color(c_dim()));
        ui.add_space(S1);
        sparkline(ui, data, col, max, 36.0);
        ui.add_space(S1);
        ui.horizontal_wrapped(|ui| {
            if small_btn(ui, "Details").clicked() {
                *goto = Some(tab);
            }
            if small_btn(ui, "Investigate").clicked() {
                crate::ui::request(ui.ctx(), crate::ui::Req::Investigate(inv));
            }
        });
    });
}

/// The numbers behind the tiles that the beginner view leaves out: the technical view's own content (the tiles above only repeat the headline of each)
fn key_readings(ui: &mut Ui, c: &Ctx) {
    let s = c.snap;
    let metric = |id: &str| c.env.latest.iter().find(|m| m.id == id && m.is_ok()).and_then(|m| m.value);
    card(ui, |ui| {
        section(ui, Icon::Performance, "Key readings");
        ui.horizontal_wrapped(|ui| {
            let per_core = s.load.0 / s.cores.len().max(1) as f64;
            stat(ui, "Load 1 / 5 / 15 min", &format!("{:.2} · {:.2} · {:.2}", s.load.0, s.load.1, s.load.2), if per_core > 1.0 { c_warn() } else { c_text() });
            ui.add_space(S3);
            stat(ui, "Load per core", &format!("{:.2}", per_core), if per_core > 1.0 { c_warn() } else { c_text() });
            ui.add_space(S3);
            stat(ui, "Memory available", &level::bytes(s.mem_avail), c_text());
            ui.add_space(S3);
            if let Some(p) = metric("mem.psi.some.avg10") {
                stat(ui, "Waiting for memory", &format!("{:.1}%", p), if p >= 10.0 { c_warn() } else { c_text() });
                ui.add_space(S3);
            }
            if s.swap_total > 0 {
                stat(ui, "Swap used", &format!("{} of {}", level::bytes(s.swap_used), level::bytes(s.swap_total)), c_text());
                ui.add_space(S3);
            }
            stat(ui, "Disk read / write", &format!("{} / {}", level::rate(s.disk_read_bps), level::rate(s.disk_write_bps)), c_text());
            ui.add_space(S3);
            stat(ui, "Network down / up", &format!("{} / {}", level::rate(s.net_rx_bps), level::rate(s.net_tx_bps)), c_text());
            ui.add_space(S3);
            if let Some(t) = nemo_monitor_core::collect::sensors::cpu_package(&c.env.latest).and_then(|m| m.value) {
                stat(ui, "Processor temperature", &format!("{:.0} °C", t), if t >= 85.0 { c_warn() } else { c_text() });
                ui.add_space(S3);
            }
            stat(ui, "Processes", &s.procs.len().to_string(), c_text());
        });
    });
}

fn technical(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    let s = c.snap;
    let w = worst(c.findings);
    let sc = crate::diagnostics::verdict(c.findings).score;
    let att = c.findings.iter().filter(|x| x.sev >= Sev::Warn).count();
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            status_icon(ui, w, 30.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(match w { Sev::Good => "System healthy", Sev::Note => "System fine, minor notes", Sev::Warn => "Attention needed", Sev::Bad => "Problem detected" }).size(20.0).strong());
                ui.add(egui::Label::new(RichText::new(format!("{} checks run, {} outside normal range. Uptime {}.", c.findings.len(), att, level::duration(s.uptime))).color(c_dim())).wrap());
            });
            ui.add_space(S3);
            stat(ui, "Health score", &format!("{} / 100", sc), if sc >= 75 { c_good() } else if sc >= 55 { c_warn() } else { c_bad() });
        });
        ui.add_space(S2);
        ui.horizontal_wrapped(|ui| {
            if btn(ui, "Open Diagnostics").clicked() {
                *goto = Some(Tab::Diagnostics);
            }
            if primary(ui, "Why is my computer slow?").clicked() {
                crate::ui::request(ui.ctx(), crate::ui::Req::Investigate("slow"));
            }
        });
    });
    ui.add_space(S3);
    desktop_card(ui, c, goto);

    let mp = mem_pct(c);
    let disk = root_disk(c);
    let du = disk.map(|d| 100.0 - d.avail as f32 * 100.0 / d.total.max(1) as f32).unwrap_or(0.0);
    let mx = History::max_of(&c.hist.net_rx, 100_000.0);
    if ui.available_width() < 980.0 {
        columns(ui, 2, |cols| {
        metric_tile(&mut cols[0], Icon::Cpu, "slow", "CPU", format!("{:.0}%", s.cpu_total), format!("{} cores", s.cores.len()), load_color(s.cpu_total, 60.0, 85.0), &c.hist.cpu, 100.0, Tab::Performance, goto);
        metric_tile(&mut cols[1], Icon::Memory, "memory", "Memory", format!("{:.0}%", mp), format!("{} of {}", level::bytes(s.mem_used), level::bytes(s.mem_total)), super::memory_color(c), &c.hist.mem, 100.0, Tab::Performance, goto);
        });
        ui.add_space(S2);
        columns(ui, 2, |cols| {
        metric_tile(&mut cols[0], Icon::Storage, "disk", "Storage", format!("{:.0}% used", du), disk.map(|d| format!("{} free", level::bytes(d.avail))).unwrap_or_default(), load_color(du, 82.0, 92.0), &c.hist.disk_w, History::max_of(&c.hist.disk_w, 1e6), Tab::Storage, goto);
        metric_tile(&mut cols[1], Icon::Network, "network", "Network", level::rate(s.net_rx_bps), format!("up {}", level::rate(s.net_tx_bps)), c_info(), &c.hist.net_rx, mx, Tab::Network, goto);
        });
    } else {
        columns(ui, 4, |cols| {
            metric_tile(&mut cols[0], Icon::Cpu, "slow", "CPU", format!("{:.0}%", s.cpu_total), format!("{} cores", s.cores.len()), load_color(s.cpu_total, 60.0, 85.0), &c.hist.cpu, 100.0, Tab::Performance, goto);
            metric_tile(&mut cols[1], Icon::Memory, "memory", "Memory", format!("{:.0}%", mp), format!("{} of {}", level::bytes(s.mem_used), level::bytes(s.mem_total)), super::memory_color(c), &c.hist.mem, 100.0, Tab::Performance, goto);
            metric_tile(&mut cols[2], Icon::Storage, "disk", "Storage", format!("{:.0}% used", du), disk.map(|d| format!("{} free", level::bytes(d.avail))).unwrap_or_default(), load_color(du, 82.0, 92.0), &c.hist.disk_w, History::max_of(&c.hist.disk_w, 1e6), Tab::Storage, goto);
            metric_tile(&mut cols[3], Icon::Network, "network", "Network", level::rate(s.net_rx_bps), format!("up {}", level::rate(s.net_tx_bps)), c_info(), &c.hist.net_rx, mx, Tab::Network, goto);
        });
    }
    ui.add_space(S3);
    key_readings(ui, c);
    ui.add_space(S3);

    columns(ui, 2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Processes, "Top processes");
            small_caps(ui, "By CPU");
            for (n, v, _) in top(c, 4, |p| p.cpu as f64) {
                ui.horizontal(|ui| {
                    app_link(ui, &n, goto);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(mono(format!("{:.1}%", v))));
                });
            }
            ui.add_space(S2);
            small_caps(ui, "By memory");
            for (n, v, _) in top(c, 4, |p| p.mem as f64) {
                ui.horizontal(|ui| {
                    app_link(ui, &n, goto);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(mono(level::bytes(v as u64))));
                });
            }
            ui.add_space(S2);
            if small_btn(ui, "Open Processes").clicked() {
                *goto = Some(Tab::Processes);
            }
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Note, "Findings");
            let list: Vec<_> = c.findings.iter().filter(|x| x.sev >= Sev::Note).take(5).collect();
            if list.is_empty() {
                ui.horizontal(|ui| {
                    status_icon(ui, Sev::Good, 16.0);
                    dim(ui, "All checks passed.");
                });
            }
            for f in list {
                ui.horizontal(|ui| {
                    status_icon(ui, f.sev, 16.0);
                    ui.label(RichText::new(crate::i18n::tr(&f.title)).strong());
                });
                ui.add(egui::Label::new(RichText::new(&f.i).color(c_dim()).size(13.0)).wrap());
                ui.add_space(S1);
            }
        });
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::System, "This computer");
        let hw = &c.slow.hardware;
        ui.horizontal_wrapped(|ui| {
            for (k, v) in [
                ("Model", if hw.model_name.is_empty() { s.host.clone() } else { hw.model_name.clone() }),
                ("Processor", if hw.chip.is_empty() { s.cpu_brand.clone() } else { hw.chip.clone() }),
                ("Memory", level::bytes(s.mem_total)),
                ("the system", s.os.clone()),
                ("Uptime", level::duration(s.uptime)),
            ] {
                ui.vertical(|ui| {
                    small_caps(ui, k);
                    ui.label(RichText::new(v).strong());
                });
                ui.add_space(S5);
            }
        });
    });
}

// ================================================================ ADVANCED

fn chart_card(ui: &mut Ui, icon: Icon, title: &str, series: &[Series], max: f32, window: usize, fmt: &dyn Fn(f32) -> String, stats_of: &std::collections::VecDeque<f32>) {
    card(ui, |ui| {
        section(ui, icon, title);
        line_chart(ui, series, max, 140.0, window, fmt);
        stats_row(ui, stats_of, window, fmt);
    });
}

fn advanced(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    let s = c.snap;
    let hw = &c.slow.hardware;
    let sc = crate::diagnostics::verdict(c.findings).score;
    let ncores = s.cores.len().max(1) as f32;

    // ---- instrument strip
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = S5;
            stat(ui, "Score", &format!("{}", sc), if sc >= 75 { c_good() } else if sc >= 55 { c_warn() } else { c_bad() });
            stat(ui, "Load 1 / 5 / 15", &format!("{:.2}  {:.2}  {:.2}", s.load.0, s.load.1, s.load.2), c_text());
            stat(ui, "Load / core", &format!("{:.2}", s.load.0 as f32 / ncores), if s.load.0 as f32 / ncores > 1.0 { c_warn() } else { c_text() });
            stat(ui, "Processes", &s.procs.len().to_string(), c_text());
            stat(ui, "Threads", &s.procs.iter().map(|p| p.threads).sum::<u32>().to_string(), c_text());
            stat(ui, "Uptime", &level::duration(s.uptime), c_text());
            stat(ui, "Swap", &level::bytes(s.swap_used), c_text());
        });
        ui.add_space(S2);
        ui.horizontal_wrapped(|ui| {
            if btn(ui, "Diagnostics console").clicked() {
                *goto = Some(Tab::Diagnostics);
            }
            if primary(ui, "Why is my computer slow?").clicked() {
                crate::ui::request(ui.ctx(), crate::ui::Req::Investigate("slow"));
            }
        });
    });
    ui.add_space(S3);
    desktop_card(ui, c, goto);
    key_readings(ui, c);
    ui.add_space(S3);

    // ---- four live charts with statistics
    let dmax = History::max_of(&c.hist.disk_r, 1e6).max(History::max_of(&c.hist.disk_w, 1e6)) * 1.1;
    let nmax = History::max_of(&c.hist.net_rx, 5e4).max(History::max_of(&c.hist.net_tx, 5e4)) * 1.1;
    let win = 120;
    columns(ui, 2, |cols| {
        chart_card(&mut cols[0], Icon::Cpu, "CPU utilisation", &[Series { data: &c.hist.cpu, color: c_accent(), name: "CPU %" }], 100.0, win, &|v| format!("{:.0}%", v), &c.hist.cpu);
        chart_card(&mut cols[1], Icon::Memory, "Memory in use", &[Series { data: &c.hist.mem, color: c_violet(), name: "RAM %" }], 100.0, win, &|v| format!("{:.0}%", v), &c.hist.mem);
    });
    ui.add_space(S2);
    columns(ui, 2, |cols| {
        chart_card(&mut cols[0], Icon::Storage, "Disk I/O (sum of process counters)", &[Series { data: &c.hist.disk_r, color: c_info(), name: "read" }, Series { data: &c.hist.disk_w, color: c_good(), name: "write" }], dmax, win, &|v| level::rate(v as u64), &c.hist.disk_w);
        chart_card(&mut cols[1], Icon::Network, "Network throughput", &[Series { data: &c.hist.net_rx, color: c_info(), name: "rx" }, Series { data: &c.hist.net_tx, color: c_good(), name: "tx" }], nmax, win, &|v| level::bits_rate(v as u64), &c.hist.net_rx);
    });
    ui.add_space(S3);

    // ---- per-core heat strip
    card(ui, |ui| {
        section(ui, Icon::Cpu, &format!("{}{}", crate::i18n::trf("Per-core load - {} logical cores", &[&s.cores.len().to_string()]), match (hw.perf_cores, hw.eff_cores) { (Some(p), Some(e)) => crate::i18n::trf(" ({} performance + {} efficiency)", &[&p.to_string(), &e.to_string()]), _ => String::new() }));
        heat_strip(ui, &s.cores);
    });
    ui.add_space(S3);

    // ---- ranked tables
    let rank = |ui: &mut Ui, title: &str, rows: Vec<(String, String, String)>| {
        card(ui, |ui| {
            small_caps(ui, title);
            egui::Grid::new(title).num_columns(3).spacing([S3, 4.0]).show(ui, |ui| {
                for (n, a, b) in rows {
                    ui.label(RichText::new(n).strong());
                    ui.label(mono(a));
                    ui.label(mono(b).color(c_dim()));
                    ui.end_row();
                }
            });
        });
    };
    columns(ui, 3, |cols| {
        let by_cpu = c.snap.procs.iter().fold(Vec::<&ProcInfo>::new(), |mut v, p| { v.push(p); v });
        let mut a = by_cpu.clone();
        a.sort_by(|x, y| y.cpu.total_cmp(&x.cpu));
        rank(&mut cols[0], "Top CPU (process)", a.iter().take(6).map(|p| (p.name.clone(), format!("{:.1}%", p.cpu), format!("pid {}", p.pid))).collect());
        let mut b = by_cpu.clone();
        b.sort_by_key(|p| std::cmp::Reverse(p.mem));
        rank(&mut cols[1], "Top RSS (process)", b.iter().take(6).map(|p| (p.name.clone(), level::bytes(p.mem), format!("virt {}", level::bytes(p.virt)))).collect());
        let mut d = by_cpu;
        d.sort_by_key(|p| std::cmp::Reverse(p.read_bps + p.write_bps));
        rank(&mut cols[2], "Top disk I/O (process)", d.iter().take(6).map(|p| (p.name.clone(), level::rate(p.write_bps), format!("r {}", level::rate(p.read_bps)))).collect());
    });
    ui.add_space(S3);

    // ---- system facts
    card(ui, |ui| {
        section(ui, Icon::System, "System facts");
        columns(ui, 2, |cols| {
            kv_grid(&mut cols[0], "facts_l", &[
                ("Model", format!("{} ({})", hw.model_name, hw.model_id)),
                ("Chip", if hw.chip.is_empty() { s.cpu_brand.clone() } else { hw.chip.clone() }),
                ("Cores", format!("{} physical / {} logical", s.physical_cores, s.cores.len())),
                ("Memory", format!("{} ({})", level::bytes(s.mem_total), hw.memory)),
                ("Host", s.host.clone()),
            ]);
            kv_grid(&mut cols[1], "facts_r", &[
                ("OS", s.os.clone()),
                ("Kernel", s.kernel.clone()),
                ("Boot time", format!("epoch {}", s.boot_time)),
                ("Uptime", format!("{} ({} s)", level::duration(s.uptime), s.uptime)),
                ("Findings", format!("{} total, worst {}", c.findings.len(), worst(c.findings).label())),
            ]);
        });
    });
    let _ = vec2(0.0, 0.0);
}
