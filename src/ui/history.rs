//! History: what happened while you were away.
//!
//! Slow moments with their cause, usage over time, the apps that used the battery and the
//! internet, crash and kernel-panic reports explained in plain language, and the cause of
//! the last restart.

use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, RichText, Ui};

use super::Ctx;
use crate::data::CrashKind;
use crate::history::{self, Sample};
use crate::icons::Icon;
use crate::level::{self, Level};
use crate::theme::*;
use crate::widgets::*;

struct Episode {
    start: u64,
    end: u64,
    peak_cpu: f32,
    peak_mem: f32,
    cause: String,
    culprit: String,
    start_str: String,
}

pub struct HistoryState {
    range: usize,
    filter: usize,
    msg: Option<(String, Instant, bool)>,
    confirm: bool,
    cache_key: (usize, usize),
    episodes: Vec<Episode>,
}

impl Default for HistoryState {
    fn default() -> Self {
        HistoryState { range: 1, filter: 0, msg: None, confirm: false, cache_key: (usize::MAX, 0), episodes: vec![] }
    }
}

fn range_secs(r: usize) -> u64 {
    [3600, 86_400, 7 * 86_400][r.min(2)]
}

fn episodes(v: &[&Sample]) -> Vec<Episode> {
    let mut out: Vec<Episode> = Vec::new();
    let mut cur: Option<(u64, u64, f32, f32, HashMap<String, u32>, HashMap<String, u32>, bool, bool)> = None;
    let flush = |cur: &mut Option<(u64, u64, f32, f32, HashMap<String, u32>, HashMap<String, u32>, bool, bool)>, out: &mut Vec<Episode>| {
        if let Some((start, end, pc, pm, cpu_apps, mem_apps, hot, memslow)) = cur.take() {
            let top_of = |m: &HashMap<String, u32>| m.iter().max_by_key(|(_, c)| **c).map(|(k, _)| k.clone()).unwrap_or_default();
            let (cause, culprit) = if hot {
                ("the computer was overheating and slowed itself down".to_string(), top_of(&cpu_apps))
            } else if memslow {
                let c = top_of(&mem_apps);
                (format!("memory was nearly full ({} held the most)", c), c)
            } else {
                let c = top_of(&cpu_apps);
                (format!("{} used most of the processor", c), c)
            };
            out.push(Episode { start, end, peak_cpu: pc, peak_mem: pm, cause, culprit, start_str: String::new() });
        }
    };
    for s in v {
        let slow = s.cpu >= 85.0 || s.mem >= 92.0 || s.limit < 100 || s.swap_mb > 3000.0;
        if !slow {
            if let Some(c) = &cur {
                if s.ts.saturating_sub(c.1) > 180 {
                    flush(&mut cur, &mut out);
                }
            }
            continue;
        }
        match cur.as_mut() {
            Some(c) if s.ts.saturating_sub(c.1) <= 180 => {
                c.1 = s.ts;
                c.2 = c.2.max(s.cpu);
                c.3 = c.3.max(s.mem);
                *c.4.entry(s.top_cpu.clone()).or_default() += 1;
                *c.5.entry(s.top_mem.clone()).or_default() += 1;
                c.6 |= s.limit < 100;
                c.7 |= s.mem >= 92.0 || s.swap_mb > 3000.0;
            }
            _ => {
                flush(&mut cur, &mut out);
                let mut ca = HashMap::new();
                let mut ma = HashMap::new();
                *ca.entry(s.top_cpu.clone()).or_default() += 1;
                *ma.entry(s.top_mem.clone()).or_default() += 1;
                cur = Some((s.ts, s.ts, s.cpu, s.mem, ca, ma, s.limit < 100, s.mem >= 92.0 || s.swap_mb > 3000.0));
            }
        }
    }
    flush(&mut cur, &mut out);
    out.reverse();
    out.truncate(12);
    for e in out.iter_mut() {
        e.start_str = history::stamp(e.start);
    }
    out
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut HistoryState) {
    let level = c.level;
    about(
        ui,
        level,
        "How History works",
        "Nemo Monitor writes down how busy your computer was, once a minute, so you can look back. If your computer froze last night, you can see what was going on - and if it restarted by itself, see why.",
        "One sample per minute (CPU, memory, swap, disk, network, battery, thermal limit and the busiest apps) is stored on this computer for two weeks, plus per-app battery and network totals. Crash and panic reports come from the system's own diagnostic logs.",
        "samples.csv (1/min, 14 d) and usage.json (per-day per-app network bytes and integrated energy score) live in ~/Library/Application Support/Nemo Monitor. Reports are parsed from ~/Library/Logs/DiagnosticReports and /Library/Logs/DiagnosticReports (.ips, .diag); shutdown cause from the unified log's 'Previous shutdown cause'.",
    );
    ui.add_space(S2);

    recording_card(ui, c, st);
    ui.add_space(S2);

    // ---------------------------------------------------------- range + data
    let cutoff = history::epoch_now().saturating_sub(range_secs(st.range));
    let v: Vec<&Sample> = c.samples.iter().filter(|s| s.ts >= cutoff).collect();
    ui.horizontal(|ui| {
        dim(ui, "Show:");
        if let Some(i) = chips(ui, &["Last hour", "Last 24 hours", "Last 7 days"], st.range, c_info()) {
            st.range = i;
        }
    });
    ui.add_space(S1);
    if v.len() < 3 {
        card(ui, |ui| {
            section(ui, Icon::History, "Not enough history yet");
            dim(ui, "Nemo Monitor records one sample per minute while it is open (or all the time if background recording is on). Come back in a few minutes.");
        });
    } else {
        charts(ui, c, &v, level, st.range);
        ui.add_space(S2);
        let key = (c.samples.len(), st.range);
        if st.cache_key != key {
            st.cache_key = key;
            st.episodes = episodes(&v);
        }
        slow_moments(ui, level, st);
        ui.add_space(S2);
        busiest(ui, c, &v, level);
    }
    ui.add_space(S2);
    crashes(ui, c, st);
    confirm_window(ui.ctx(), st);
}

fn recording_card(ui: &mut Ui, c: &Ctx, st: &mut HistoryState) {
    let level = c.level;
    let bg = history::collector_running();
    let installed = history::collector_installed();
    card(ui, |ui| {
        section(ui, Icon::History, level.pick("Is Nemo Monitor remembering?", "Recording", "Recorder"));
        let span = match (c.samples.first(), c.samples.last()) {
            (Some(a), Some(b)) if b.ts > a.ts + 60 => format!("{} of history", level::duration(b.ts - a.ts)),
            _ => "less than a minute of history".into(),
        };
        ui.horizontal_wrapped(|ui| {
            status_chip(ui, if bg || installed { crate::diagnostics::Sev::Good } else { crate::diagnostics::Sev::Note }, if bg { "Recording in the background" } else if installed { "Background recording is on" } else { "Recording while Nemo Monitor is open" });
            dim(ui, if c.samples.is_empty() { "No samples recorded yet".to_string() } else { format!("{} samples · {}", c.samples.len(), span) });
        });
        ui.add(egui::Label::new(RichText::new(level.pick(
            "While Nemo Monitor is closed nothing is recorded. Turn on background recording so you can look back at nights and weekends too.",
            "Without the background recorder, history only covers the times Nemo Monitor was open.",
            "Optional LaunchAgent local.tasklens.collector runs `Nemo Monitor --collect` (RunAtLoad, KeepAlive, Nice 10, low-priority I/O) and appends one row per minute.",
        )).color(c_dim())).wrap());
        ui.add_space(S1);
        ui.horizontal(|ui| {
            if cfg!(target_os = "macos") {
                if installed {
                    if btn(ui, "Turn off background recording").clicked() {
                        st.msg = Some(match history::uninstall_collector() {
                            Ok(m) => (m, Instant::now(), true),
                            Err(e) => (e, Instant::now(), false),
                        });
                    }
                } else if primary(ui, "Keep recording in the background...").clicked() {
                    st.confirm = true;
                }
            }
            if let Some((m, t, ok)) = &st.msg {
                if t.elapsed().as_secs() < 10 {
                    ui.label(RichText::new(m).color(if *ok { c_good() } else { c_bad() }));
                }
            }
        });
    });
}

fn confirm_window(ctx: &egui::Context, st: &mut HistoryState) {
    if !st.confirm {
        return;
    }
    let mut decision = 0;
    egui::Window::new(RichText::new("Record in the background?").strong()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.add(egui::Label::new("This adds a small helper that starts when you log in and records how busy your computer is once a minute. It uses almost no CPU and stores everything locally.").wrap());
        ui.add_space(S1);
        ui.add(egui::Label::new(RichText::new("It is installed as ~/Library/LaunchAgents/local.tasklens.collector.plist. You can turn it off here at any time.").color(c_dim())).wrap());
        ui.add_space(S2);
        ui.horizontal(|ui| {
            if btn(ui, "Cancel").clicked() {
                decision = 2;
            }
            if primary(ui, "Turn on").clicked() {
                decision = 1;
            }
        });
    });
    match decision {
        1 => {
            st.msg = Some(match history::install_collector() {
                Ok(m) => (m, Instant::now(), true),
                Err(e) => (e, Instant::now(), false),
            });
            st.confirm = false;
        }
        2 => st.confirm = false,
        _ => {}
    }
}

fn charts(ui: &mut Ui, c: &Ctx, v: &[&Sample], level: Level, range: usize) {
    let mk = |f: &dyn Fn(&Sample) -> f32| -> VecDeque<f32> { v.iter().map(|s| f(s)).collect() };
    let cpu = mk(&|s| s.cpu);
    let mem = mk(&|s| s.mem);
    let dw = mk(&|s| s.disk_w);
    let dr = mk(&|s| s.disk_r);
    let rx = mk(&|s| s.net_rx);
    let tx = mk(&|s| s.net_tx);
    let n = v.len();
    let _ = (c, range);
    if level == Level::Beginner {
        card(ui, |ui| {
            section(ui, Icon::Performance, "How busy was your computer?");
            line_chart_t(ui, &[Series { data: &cpu, color: c_accent(), name: "Processor" }, Series { data: &mem, color: c_violet(), name: "Memory" }], 100.0, 170.0, n, &|x| format!("{:.0}%", x), 60.0);
        });
        return;
    }
    ui.columns(2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Cpu, "CPU");
            line_chart_t(ui, &[Series { data: &cpu, color: c_accent(), name: "CPU %" }], 100.0, 140.0, n, &|x| format!("{:.0}%", x), 60.0);
            if level == Level::Advanced {
                stats_row(ui, &cpu, n, &|x| format!("{:.0}%", x));
            }
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Memory, "Memory");
            line_chart_t(ui, &[Series { data: &mem, color: c_violet(), name: "RAM %" }], 100.0, 140.0, n, &|x| format!("{:.0}%", x), 60.0);
            if level == Level::Advanced {
                stats_row(ui, &mem, n, &|x| format!("{:.0}%", x));
            }
        });
    });
    ui.add_space(S2);
    ui.columns(2, |cols| {
        let dmax = dw.iter().chain(dr.iter()).cloned().fold(1e6, f32::max) * 1.1;
        let nmax = rx.iter().chain(tx.iter()).cloned().fold(5e4, f32::max) * 1.1;
        card(&mut cols[0], |ui| {
            section(ui, Icon::Storage, "Disk");
            line_chart_t(ui, &[Series { data: &dr, color: c_info(), name: "read" }, Series { data: &dw, color: c_good(), name: "write" }], dmax, 140.0, n, &|x| level::rate(x as u64), 60.0);
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Network, "Network");
            line_chart_t(ui, &[Series { data: &rx, color: c_info(), name: "down" }, Series { data: &tx, color: c_good(), name: "up" }], nmax, 140.0, n, &|x| level::rate(x as u64), 60.0);
        });
    });
}

fn slow_moments(ui: &mut Ui, level: Level, st: &HistoryState) {
    card(ui, |ui| {
        section(ui, Icon::Warn, level.pick("When did my computer feel slow?", "Slow moments", "Slow episodes (CPU >= 85%, RAM >= 92%, swap > 3 GB or thermal limit)"));
        if st.episodes.is_empty() {
            ui.horizontal(|ui| {
                status_icon(ui, crate::diagnostics::Sev::Good, 18.0);
                ui.label("No slow moments in this period.");
            });
            return;
        }
        for e in &st.episodes {
            let mins = ((e.end - e.start) / 60).max(1);
            ui.horizontal_wrapped(|ui| {
                status_icon(ui, crate::diagnostics::Sev::Warn, 16.0);
                ui.label(RichText::new(&e.start_str).strong());
                ui.label(RichText::new(format!("for about {} min", mins)).color(c_dim()));
            });
            ui.add(egui::Label::new(RichText::new(match level {
                Level::Beginner => format!("Your computer was slow because {}.", e.cause),
                Level::Intermediate => format!("Cause: {}. Peak CPU {:.0}%, peak RAM {:.0}%.", e.cause, e.peak_cpu, e.peak_mem),
                Level::Advanced => format!("{}; peak CPU {:.1}%, peak RAM {:.1}%, top app {}; {} samples.", e.cause, e.peak_cpu, e.peak_mem, if e.culprit.is_empty() { "-" } else { &e.culprit }, mins),
            }).color(c_text())).wrap());
            ui.add_space(S1);
        }
    });
}

fn busiest(ui: &mut Ui, c: &Ctx, v: &[&Sample], level: Level) {
    let mut cpu: HashMap<&str, (u32, f32)> = HashMap::new();
    let mut mem: HashMap<&str, (u32, f32)> = HashMap::new();
    for s in v {
        if !s.top_cpu.is_empty() {
            let e = cpu.entry(s.top_cpu.as_str()).or_default();
            e.0 += 1;
            e.1 += s.top_cpu_pct;
        }
        if !s.top_mem.is_empty() {
            let e = mem.entry(s.top_mem.as_str()).or_default();
            e.0 += 1;
            e.1 += s.top_mem_mb;
        }
    }
    let mut cpu: Vec<_> = cpu.into_iter().collect();
    cpu.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    let mut mem: Vec<_> = mem.into_iter().collect();
    mem.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    let usage = c.usage.recent(7);
    let total_e: f64 = usage.energy.values().sum::<f64>().max(1.0);
    let mut en: Vec<(&String, &f64)> = usage.energy.iter().collect();
    en.sort_by(|a, b| b.1.total_cmp(a.1));
    let mut net: Vec<(&String, &(u64, u64))> = usage.net.iter().collect();
    net.sort_by_key(|(_, (r, t))| std::cmp::Reverse(r + t));
    let max_net = net.first().map(|(_, (r, t))| r + t).unwrap_or(1).max(1);

    ui.columns(2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Cpu, level.pick("Busiest apps in this period", "Top CPU and memory apps", "Top apps (minutes as #1)"));
            small_caps(ui, level.pick("Used the processor most", "CPU", "CPU"));
            for (n, (m, sum)) in cpu.iter().take(5) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*n).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(match level { Level::Beginner => format!("{} min", m), _ => format!("{} min · avg {:.0}%", m, sum / *m as f32) }).color(c_dim()));
                    });
                });
            }
            ui.add_space(S2);
            small_caps(ui, level.pick("Held the most memory", "Memory", "Memory"));
            for (n, (m, sum)) in mem.iter().take(5) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*n).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(match level { Level::Beginner => format!("{} min", m), _ => format!("{} min · avg {}", m, level::bytes((sum / *m as f32 * 1_048_576.0) as u64)) }).color(c_dim()));
                    });
                });
            }
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Battery, level.pick("Battery and internet by app (recent days)", "Energy and network by app", "Per-app energy share and bytes (recorded days)"));
            if en.is_empty() && net.is_empty() {
                dim(ui, "Not enough per-app data recorded yet. It builds up while Nemo Monitor is running.");
            }
            if !en.is_empty() {
                small_caps(ui, level.pick("Used the battery most", "Energy impact share", "Energy (share of integrated score)"));
                for (n, s) in en.iter().take(5) {
                    let pct = **s / total_e * 100.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(n.as_str()).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(mono(format!("{:.0}%", pct))));
                    });
                    bar(ui, pct as f32 / 100.0, c_warn(), 6.0);
                }
            }
            if !net.is_empty() {
                ui.add_space(S2);
                small_caps(ui, level.pick("Used the internet most", "Data moved (down + up)", "Bytes down / up"));
                for (n, (r, t)) in net.iter().take(5) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(n.as_str()).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(mono(if level == Level::Advanced { format!("{} / {}", level::bytes(*r), level::bytes(*t)) } else { level::bytes(r + t) }));
                        });
                    });
                    bar(ui, (r + t) as f32 / max_net as f32, c_info(), 6.0);
                }
            }
        });
    });
}

fn kind_color(k: CrashKind) -> Color32 {
    match k {
        CrashKind::KernelPanic => c_bad(),
        CrashKind::Jetsam | CrashKind::AppCrash => c_warn(),
        CrashKind::CpuResource | CrashKind::DiskWrites | CrashKind::Hang => c_info(),
        _ => c_dim(),
    }
}

fn crashes(ui: &mut Ui, c: &Ctx, st: &mut HistoryState) {
    let level = c.level;
    card(ui, |ui| {
        section(ui, Icon::System, level.pick("Crashes and restarts", "Crashes, panics and restarts", "Diagnostic reports and shutdown cause"));
        // last shutdown
        let sd = &c.slow.shutdown;
        if sd.checked {
            ui.horizontal_wrapped(|ui| {
                small_caps(ui, level.pick("Last restart", "Previous shutdown", "Previous shutdown cause"));
                if let Some(code) = sd.code {
                    if level == Level::Advanced {
                        ui.label(mono(format!("code {}", code)).color(c_faint()));
                    }
                }
            });
            ui.add(egui::Label::new(RichText::new(&sd.plain).color(c_text())).wrap());
            ui.add_space(S2);
        }
        let all = &c.slow.crashes;
        if all.is_empty() {
            ui.horizontal(|ui| {
                status_icon(ui, crate::diagnostics::Sev::Good, 18.0);
                ui.label("No crash or panic reports in the last 30 days.");
            });
            return;
        }
        let labels = ["All", "App crashes", "Memory kills", "System crashes", "Other"];
        if let Some(i) = chips(ui, &labels, st.filter, c_warn()) {
            st.filter = i;
        }
        ui.add_space(S1);
        let list: Vec<&crate::data::CrashReport> = all
            .iter()
            .filter(|r| match st.filter {
                1 => matches!(r.kind, CrashKind::AppCrash | CrashKind::UserFault),
                2 => r.kind == CrashKind::Jetsam,
                3 => r.kind == CrashKind::KernelPanic,
                4 => matches!(r.kind, CrashKind::CpuResource | CrashKind::DiskWrites | CrashKind::Hang | CrashKind::Other),
                _ => true,
            })
            .collect();
        dim(ui, format!("{} reports in the last 30 days", list.len()));
        egui::ScrollArea::vertical().id_salt("crash_scroll").max_height(520.0).auto_shrink([false, false]).show(ui, |ui| {
            for (i, r) in list.iter().take(40).enumerate() {
                egui::Frame::new().fill(c_inset()).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        pill(ui, r.kind.label(), kind_color(r.kind));
                        ui.label(RichText::new(&r.headline).strong());
                        ui.label(RichText::new(&r.when).color(c_dim()).size(12.5));
                    });
                    ui.add(egui::Label::new(RichText::new(&r.plain).color(c_text())).wrap());
                    if level != Level::Beginner && !r.details.is_empty() {
                        egui::CollapsingHeader::new(RichText::new("Technical details").color(c_dim())).id_salt(("crash", i)).show(ui, |ui| {
                            kv_grid(ui, &format!("crash_kv_{}", i), &r.details.iter().map(|(k, v)| (k.as_str(), v.clone())).collect::<Vec<_>>());
                            if level == Level::Advanced {
                                ui.label(mono(&r.path).color(c_faint()));
                                if small_btn(ui, "Reveal report file").clicked() {
                                    crate::cleanup::reveal(std::path::Path::new(&r.path));
                                }
                            }
                        });
                    }
                });
                ui.add_space(S1);
            }
        });
    });
}
