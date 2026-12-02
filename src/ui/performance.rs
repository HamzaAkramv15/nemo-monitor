//! Performance: CPU, Memory and Power, with history charts.

use eframe::egui::{self, vec2, RichText, Ui};

use super::Ctx;
use crate::level::{self, Level};
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct PerfState {
    pub tab: usize,
    pub window: usize,
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut PerfState, _goto: &mut super::Goto) {
    if st.window == 0 {
        st.window = 120;
    }
    ui.horizontal(|ui| {
        // the tab bar is the page's own (Processor / Memory / Graphics / Storage / Network / Power & heat, in the header); here only the time window
        let ask = match st.tab { 0 => ("slow", "Why is it slow?"), 1 => ("memory", "Why is memory filling up?"), _ => ("hot", "Why is it hot?") };
        if small_btn(ui, crate::i18n::tr(ask.1)).clicked() {
            super::request(ui.ctx(), super::Req::Investigate(ask.0));
        }
        if st.tab == 2 && small_btn(ui, crate::i18n::tr("What is draining the battery?")).clicked() {
            super::request(ui.ctx(), super::Req::Investigate("battery"));
        }
        ui.add_space(14.0);
        dim(ui, "History:");
        if let Some(i) = chips(ui, &["1 min", "2 min", "5 min"], match st.window { 60 => 0, 120 => 1, _ => 2 }, c_cyan()) {
            st.window = [60, 120, 300][i];
        }
    });
    ui.add_space(8.0);
    match st.tab {
        0 => cpu(ui, c, st),
        1 => memory(ui, c, st),
        _ => power(ui, c),
    }
}

fn cpu(ui: &mut Ui, c: &Ctx, st: &PerfState) {
    let (s, level) = (c.snap, c.level);
    about(
        ui,
        level,
        "The processor",
        "The processor is your computer's brain. It can only think about a few things at once, so it rapidly switches between jobs. When the line is full at 100%, everything feels slow. Low numbers just mean it is resting - that is good.",
        "The CPU executes instructions for every running program. Usage is the share of time its cores were busy. Short spikes are normal; sustained 90%+ means something is hogging it. 'Load average' counts how many tasks wanted a core.",
        "Per-core utilisation sampled once per second. Load average is the exponentially damped count of runnable (+ uninterruptible) tasks over 1/5/15 min; compare against logical core count. Frequency is the max P-state reported by the OS.",
    );
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            stat(ui, level.pick("Busy", "Usage", "Utilisation"), &format!("{:.0}%", s.cpu_total), load_color(s.cpu_total, 60.0, 85.0));
            ui.add_space(24.0);
            stat(ui, level.pick("Things it can do at once", "Logical CPUs (threads)", "Cores (phys/logical)"), &if level == Level::Advanced { format!("{} / {}", s.physical_cores, s.cores.len()) } else { s.cores.len().to_string() }, c_text());
            if level != Level::Beginner && s.cpu_freq_mhz > 0 {
                ui.add_space(24.0);
                stat(ui, "Max speed", &format!("{:.2} GHz", s.cpu_freq_mhz as f32 / 1000.0), c_text());
            }
            if level == Level::Advanced {
                ui.add_space(24.0);
                stat(ui, "Load 1/5/15", &format!("{:.2}  {:.2}  {:.2}", s.load.0, s.load.1, s.load.2), c_text());
            }
            ui.add_space(24.0);
            stat(ui, "Switched on", &level::duration(s.uptime), c_text());
        });
        ui.add_space(8.0);
        line_chart(ui, &[Series { data: &c.hist.cpu, color: c_accent(), name: "CPU %" }], 100.0, 190.0, st.window, &|v| format!("{:.0}%", v));
    });
    ui.add_space(10.0);
    if level == Level::Intermediate {
        card(ui, |ui| {
            title(ui, "Each core");
            ui.add_space(4.0);
            let cols = if level == Level::Advanced { 2 } else { 3 };
            egui::Grid::new("cores").num_columns(cols * 2).spacing([14.0, 6.0]).show(ui, |ui| {
                for (i, v) in s.cores.iter().enumerate() {
                    ui.label(RichText::new(format!("core {}", i)).color(c_dim()));
                    ui.allocate_ui(vec2(190.0, 14.0), |ui| {
                        ui.horizontal(|ui| {
                            ui.allocate_ui(vec2(130.0, 14.0), |ui| bar(ui, v / 100.0, load_color(*v, 60.0, 85.0), 8.0));
                            ui.label(format!("{:.0}%", v));
                        });
                    });
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        ui.add_space(10.0);
    }
    card(ui, |ui| {
        title(ui, level.pick("What is keeping it busy?", "Top CPU consumers", "Top CPU consumers (% of one core)"));
        let mut v: Vec<_> = s.procs.iter().collect();
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        for p in v.iter().take(if level == Level::Beginner { 4 } else { 8 }) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.app).strong());
                if level == Level::Advanced {
                    dim(ui, format!("pid {}", p.pid));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(if level == Level::Beginner { format!("{:.0}% of your computer", p.cpu / s.cores.len().max(1) as f32) } else { format!("{:.1}%", p.cpu) });
                });
            });
        }
    });
    if level == Level::Advanced {
        ui.add_space(S3);
        cpu_advanced(ui, c, st);
    }
}

fn memory(ui: &mut Ui, c: &Ctx, st: &PerfState) {
    let (s, level) = (c.snap, c.level);
    about(
        ui,
        level,
        "Memory (RAM)",
        "Memory is your computer's desk: the bigger it is, the more open things it can keep in front of it. When the desk is full, the computer puts things in a drawer (the drive), which is much slower. A full desk is normal - the system fills spare space on purpose.",
        "RAM holds the data of running programs. The system keeps recently used data cached and compresses idle memory before it resorts to swap. What matters is not how full memory is, but whether swap use is growing and the system feels slow ('memory pressure').",
        "Breakdown from vm_stat: wired (kernel, cannot be paged), active, inactive (reclaimable cache), compressed (compressor pool), free. Swap in/out counters show actual paging activity; growing swapouts under load indicate genuine pressure.",
    );
    ui.add_space(8.0);
    let pct = if s.mem_total > 0 { s.mem_used as f32 * 100.0 / s.mem_total as f32 } else { 0.0 };
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            stat(ui, level.pick("In use", "Used", "Used"), &if level == Level::Beginner { level::bytes_words(s.mem_used) } else { level::bytes(s.mem_used) }, load_color(pct, 75.0, 90.0));
            ui.add_space(24.0);
            stat(ui, level.pick("Total", "Installed", "Physical"), &level::bytes(s.mem_total), c_text());
            ui.add_space(24.0);
            stat(ui, level.pick("Overflow on drive", "Swap used", "Swap used / total"), &if level == Level::Advanced { format!("{} / {}", level::bytes(s.swap_used), level::bytes(s.swap_total)) } else { level::bytes(s.swap_used) }, if s.swap_used > 2_000_000_000 { c_warn() } else { c_text() });
        });
        ui.add_space(8.0);
        // Linux: in use by programs / kept ready to speed things up (cache, given back when a program asks) / empty
        {
            let get = |id: &str| c.env.latest.iter().find(|m| m.id == id && m.is_ok()).and_then(|m| m.value);
            if let (Some(total), Some(avail), Some(free)) = (get("mem.total"), get("mem.available"), get("mem.free")) {
                let used = (total - avail).max(0.0);
                let cache = (avail - free).max(0.0);
                let t = total.max(1.0) as f32;
                let segs = [(used as f32 / t, c_accent()), (cache as f32 / t, c_cyan().linear_multiply(0.7)), (free as f32 / t, c_good().linear_multiply(0.7))];
                stacked_bar(ui, &segs, 26.0);
                ui.horizontal_wrapped(|ui| {
                    legend_dot(ui, c_accent(), &format!("{} {}", crate::i18n::tr(level.pick("In use by programs", "In use by programs", "Used (total − available)")), level::bytes(used as u64)));
                    legend_dot(ui, c_cyan().linear_multiply(0.7), &format!("{} {}", crate::i18n::tr(level.pick("Kept ready to speed things up", "Cache (reclaimable)", "Cache and buffers (reclaimable)")), level::bytes(cache as u64)));
                    legend_dot(ui, c_good().linear_multiply(0.7), &format!("{} {}", crate::i18n::tr("Empty"), level::bytes(free as u64)));
                });
                // cached memory is not lost memory: say it where people look for the reason their RAM seems full
                dim(ui, crate::i18n::tr(level.pick(
                    "The computer uses spare memory to keep files it may need again. That memory is given back the moment a program asks for it, so it does not count as used, and a full-looking memory is normal.",
                    "Linux fills free RAM with the file cache on purpose. Cache is reclaimable: it counts as available, not as used. Low 'empty' memory is normal; what matters is 'available' and whether programs wait for memory.",
                    "Used = MemTotal − MemAvailable. MemAvailable already counts the reclaimable cache (Cached, Buffers, SReclaimable), so 'free' alone understates what a program can get. Pressure and swap traffic say whether memory is short.",
                )));
            }
        }
        if let (Some(vm), true) = (&c.slow.vm, level != Level::Beginner) {
            let total = s.mem_total.max(1) as f32;
            let ps = vm.page_size;
            let wired = (vm.wired * ps) as f32;
            let active = (vm.active * ps) as f32;
            let inactive = (vm.inactive * ps) as f32;
            let comp = (vm.compressed * ps) as f32;
            let free = ((vm.free + vm.speculative) * ps) as f32;
            let segs = [(wired / total, c_accent()), (active / total, c_violet()), (comp / total, c_warn()), (inactive / total, c_cyan().linear_multiply(0.7)), (free / total, c_good().linear_multiply(0.7))];
            stacked_bar(ui, &segs, 26.0);
            ui.horizontal_wrapped(|ui| {
                legend_dot(ui, c_accent(), &format!("Wired {}", level::bytes(wired as u64)));
                legend_dot(ui, c_violet(), &format!("Active {}", level::bytes(active as u64)));
                legend_dot(ui, c_warn(), &format!("Compressed {}", level::bytes(comp as u64)));
                legend_dot(ui, c_cyan().linear_multiply(0.7), &format!("Inactive (cache) {}", level::bytes(inactive as u64)));
                legend_dot(ui, c_good().linear_multiply(0.7), &format!("Free {}", level::bytes(free as u64)));
            });
            if level == Level::Advanced {
                dim(ui, format!("File-backed {} · Anonymous {} · Swapins {} · Swapouts {} · page size {} B", level::bytes(vm.file_backed * ps), level::bytes(vm.anonymous * ps), vm.swapins, vm.swapouts, ps));
            }
        } else {
            stacked_bar(ui, &[(pct / 100.0, load_color(pct, 75.0, 90.0))], 22.0);
            dim(ui, level.pick(
                if pct < 70.0 { "The desk has plenty of room." } else if pct < 90.0 { "The desk is getting full, but the system manages that well." } else { "The desk is almost full - things may feel slow." },
                "",
                "",
            ));
        }
        ui.add_space(8.0);
        line_chart(ui, &[Series { data: &c.hist.mem, color: c_violet(), name: "Memory used %" }], 100.0, 170.0, st.window, &|v| format!("{:.0}%", v));
    });
    ui.add_space(10.0);
    card(ui, |ui| {
        title(ui, level.pick("Who holds the most memory?", "Top memory users", "Top by resident memory"));
        let mut v: Vec<_> = s.procs.iter().collect();
        v.sort_by(|a, b| b.mem.cmp(&a.mem));
        let mut seen = std::collections::HashSet::new();
        let mut shown = 0;
        for p in v {
            if !seen.insert(p.app.clone()) {
                continue;
            }
            let total: u64 = s.procs.iter().filter(|q| q.app == p.app).map(|q| q.mem).sum();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.app).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(if level == Level::Beginner { level::bytes_words(total) } else { level::bytes(total) });
                });
            });
            shown += 1;
            if shown >= if level == Level::Beginner { 5 } else { 10 } {
                break;
            }
        }
        if level != Level::Beginner {
            dim(ui, "Apps are summed across all their helper processes.");
        }
    });
    if level == Level::Advanced {
        ui.add_space(S3);
        memory_advanced(ui, c, st);
    }
}

fn power(ui: &mut Ui, c: &Ctx) {
    let level = c.level;
    about(
        ui,
        level,
        "Power and heat",
        "Your computer uses battery whenever it works hard, and gets warm. If it gets too hot, it protects itself by slowing down. A healthy battery holds most of its original charge.",
        "Battery health is how much charge the battery can still hold compared to when new, plus the number of charge cycles it has been through. Thermal throttling reduces processor speed when the chip is too hot.",
        "Battery data from pmset and system_profiler (cycle count, condition, maximum capacity). Thermal state is the OS speed limit from `pmset -g therm`; 100 = unrestricted.",
    );
    ui.add_space(8.0);
    card(ui, |ui| {
        title(ui, level.pick("Battery", "Battery", "Battery (IOPower)"));
        match &c.slow.battery {
            None => dim(ui, level.pick("This computer has no battery (it is always plugged in).", "No internal battery detected.", "pmset -g batt reports no InternalBattery.")),
            Some(b) => {
                let pct = b.percent.unwrap_or(0);
                ui.horizontal(|ui| {
                    gauge(ui, pct as f32 / 100.0, if pct < 20 && !b.on_ac { c_bad() } else { c_good() }, &format!("{}%", pct), if b.on_ac { "plugged in" } else { "on battery" }, 120.0);
                    ui.vertical(|ui| {
                        kv(ui, "Status", &b.state);
                        if !b.remaining.is_empty() {
                            kv(ui, level.pick("Time left", "Time remaining", "Estimated remaining"), &b.remaining);
                        }
                        if !b.max_capacity.is_empty() {
                            kv_help(ui, level.pick("Health", "Maximum capacity", "MaximumCapacity"), &b.max_capacity, "How much charge the battery holds now compared with when it was new.");
                        }
                        if level != Level::Beginner {
                            if let Some(cy) = b.cycles {
                                kv_help(ui, "Charge cycles", &cy.to_string(), "One cycle = using 100% of the battery's capacity (not necessarily at once). Most laptop batteries are rated for 1000.");
                            }
                            if !b.condition.is_empty() {
                                kv(ui, "Condition", &b.condition);
                            }
                        }
                    });
                });
            }
        }
    });
    ui.add_space(10.0);
    energy_card(ui, c);
    ui.add_space(10.0);
    card(ui, |ui| {
        title(ui, level.pick("Heat", "Thermal state", "Thermal state"));
        match c.slow.speed_limit {
            Some(l) if l < 100 => {
                ui.label(RichText::new(level.pick(
                    &format!("Too hot - running at {}% speed to cool off.", l),
                    &format!("Thermal throttling active: CPU limited to {}% of normal speed.", l),
                    &format!("CPU_Speed_Limit = {}", l),
                )).color(c_bad()));
            }
            Some(_) => {
                ui.label(RichText::new(level.pick("Cool enough - running at full speed.", "No throttling: the CPU may run at full speed.", "CPU_Speed_Limit = 100 (no thermal restriction)")).color(c_good()));
            }
            None => dim(ui, "Thermal state is not available on this system."),
        }
        if level == Level::Advanced {
            dim(ui, "Per-sensor temperatures need privileged access (powermetrics) and are not read by this app.");
        }
        ui.add_space(6.0);
        dim(ui, level.pick(
            "A hot computer usually means a heavy app is running. Check the Processes tab.",
            "Sustained load, blocked vents or a hot room raise temperature. See which processes use the CPU.",
            "Correlate CPU history with throttle events; kernel_task CPU residency rises as the thermal governor injects idle.",
        ));
    });
    if level == Level::Advanced {
        ui.add_space(S3);
        power_advanced(ui, c);
    }
}

// ============================================================ ADVANCED extras

use crate::icons::Icon;
use crate::state::{stats, History};

fn cpu_advanced(ui: &mut Ui, c: &Ctx, st: &PerfState) {
    let s = c.snap;
    let hw = &c.slow.hardware;
    card(ui, |ui| {
        section(ui, Icon::Cpu, "Per-core load");
        heat_strip(ui, &s.cores);
        ui.add_space(S2);
        let sorted = {
            let mut v = s.cores.clone();
            v.sort_by(|a, b| b.total_cmp(a));
            v
        };
        let spread = sorted.first().copied().unwrap_or(0.0) - sorted.last().copied().unwrap_or(0.0);
        kv_grid(ui, "cpu_adv_kv", &[
            ("Topology", format!("{} physical / {} logical{}", s.physical_cores, s.cores.len(), match (hw.perf_cores, hw.eff_cores) { (Some(p), Some(e)) => format!("  ({} performance + {} efficiency)", p, e), _ => String::new() })),
            ("Busiest / idlest core", format!("{:.0}% / {:.0}%  (spread {:.0} points)", sorted.first().copied().unwrap_or(0.0), sorted.last().copied().unwrap_or(0.0), spread)),
            ("Load average", format!("{:.2} / {:.2} / {:.2}   ({:.2} per core)", s.load.0, s.load.1, s.load.2, s.load.0 / s.cores.len().max(1) as f64)),
            ("CPU 5 min", { let t = stats(&c.hist.cpu, 300); format!("min {:.0}%  avg {:.1}%  p95 {:.0}%  max {:.0}%", t.min, t.mean, t.p95, t.max) }),
        ]);
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Performance, "Load average (1 min)");
        let mx = (s.cores.len() as f32 * 2.0).max(History::max_of(&c.hist.load1, 1.0));
        line_chart(ui, &[Series { data: &c.hist.load1, color: c_violet(), name: "load 1 min" }], mx, 130.0, st.window, &|v| format!("{:.1}", v));
        stats_row(ui, &c.hist.load1, st.window, &|v| format!("{:.2}", v));
        dim(ui, "A value above the logical core count means runnable threads are queuing for a core.");
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Processes, "Heaviest processes (cumulative CPU time)");
        let mut v: Vec<_> = s.procs.iter().collect();
        v.sort_by_key(|p| std::cmp::Reverse(p.cpu_time_s));
        egui::Grid::new("cpu_time_rank").num_columns(6).spacing([S4, 4.0]).show(ui, |ui| {
            for h in ["Process", "PID", "CPU now", "CPU time", "Threads", "Nice"] {
                ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
            }
            ui.end_row();
            for p in v.iter().take(10) {
                ui.label(RichText::new(&p.name).strong());
                ui.label(mono(p.pid.to_string()));
                ui.label(mono(format!("{:.1}%", p.cpu)));
                ui.label(mono(level::duration(p.cpu_time_s)));
                ui.label(mono(p.threads.to_string()));
                ui.label(mono(p.nice.to_string()));
                ui.end_row();
            }
        });
    });
}

fn memory_advanced(ui: &mut Ui, c: &Ctx, st: &PerfState) {
    let s = c.snap;
    columns(ui, 2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Memory, "Page counters (vm_stat)");
            match &c.slow.vm {
                None => dim(ui, "vm_stat is not available on this system."),
                Some(vm) => {
                    let ps = vm.page_size;
                    let total = s.mem_total.max(1) as f64;
                    let row = |name: &str, pages: u64| (name.to_string(), format!("{:>12} pages  {:>10}  {:>5.1}%", pages, level::bytes(pages * ps), (pages * ps) as f64 * 100.0 / total));
                    let rows = [row("Wired", vm.wired), row("Active", vm.active), row("Inactive", vm.inactive), row("Speculative", vm.speculative), row("Free", vm.free), row("Compressor", vm.compressed), row("File-backed", vm.file_backed), row("Anonymous", vm.anonymous)];
                    egui::Grid::new("pages").num_columns(2).spacing([S4, 4.0]).show(ui, |ui| {
                        for (k, v) in rows {
                            ui.label(RichText::new(k).color(c_dim()));
                            ui.label(mono(v));
                            ui.end_row();
                        }
                    });
                    ui.add_space(S1);
                    dim(ui, format!("Page size {} B  ·  swapins {}  ·  swapouts {}", ps, vm.swapins, vm.swapouts));
                }
            }
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Memory, "Swap and pressure");
            kv_grid(ui, "swap_kv", &[
                ("Swap used", format!("{} of {}", level::bytes(s.swap_used), level::bytes(s.swap_total))),
                ("RAM used", format!("{} of {}  ({:.1}%)", level::bytes(s.mem_used), level::bytes(s.mem_total), s.mem_used as f64 * 100.0 / s.mem_total.max(1) as f64)),
                ("Available", level::bytes(s.mem_avail)),
                ("RAM 5 min", { let t = stats(&c.hist.mem, 300); format!("min {:.0}%  avg {:.1}%  p95 {:.0}%  max {:.0}%", t.min, t.mean, t.p95, t.max) }),
            ]);
            ui.add_space(S2);
            stats_row(ui, &c.hist.mem, st.window, &|v| format!("{:.1}%", v));
            dim(ui, "Pressure is compressor growth followed by swapouts, not a high 'used' figure.");
        });
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Processes, "Largest resident processes");
        let mut v: Vec<_> = s.procs.iter().collect();
        v.sort_by_key(|p| std::cmp::Reverse(p.mem));
        egui::Grid::new("rss_rank").num_columns(6).spacing([S4, 4.0]).show(ui, |ui| {
            for h in ["Process", "PID", "RSS", "% of RAM", "Virtual", "Virt / RSS"] {
                ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
            }
            ui.end_row();
            for p in v.iter().take(10) {
                ui.label(RichText::new(&p.name).strong());
                ui.label(mono(p.pid.to_string()));
                ui.label(mono(level::bytes(p.mem)));
                ui.label(mono(format!("{:.2}%", p.mem as f64 * 100.0 / s.mem_total.max(1) as f64)));
                ui.label(mono(level::bytes(p.virt)));
                ui.label(mono(format!("{:.0}x", p.virt as f64 / p.mem.max(1) as f64)));
                ui.end_row();
            }
        });
    });
}

fn power_advanced(ui: &mut Ui, c: &Ctx) {
    card(ui, |ui| {
        section(ui, Icon::Battery, "Power facts");
        let mut rows: Vec<(&str, String)> = Vec::new();
        match &c.slow.battery {
            Some(b) => {
                rows.push(("Charge", format!("{}%  ({})", b.percent.map(|x| x.to_string()).unwrap_or("?".into()), b.state)));
                rows.push(("Source", if b.on_ac { "AC power".into() } else { "Battery".into() }));
                rows.push(("Time remaining", if b.remaining.is_empty() { "n/a".into() } else { b.remaining.clone() }));
                rows.push(("Cycle count", b.cycles.map(|x| x.to_string()).unwrap_or("n/a".into())));
                rows.push(("Condition", if b.condition.is_empty() { "n/a".into() } else { b.condition.clone() }));
                rows.push(("Maximum capacity", if b.max_capacity.is_empty() { "n/a".into() } else { b.max_capacity.clone() }));
            }
            None => rows.push(("Battery", "none detected".into())),
        }
        rows.push(("CPU speed limit", c.slow.speed_limit.map(|l| format!("{}%", l)).unwrap_or("not reported".into())));
        kv_grid(ui, "power_adv", &rows);
        ui.add_space(S1);
        dim(ui, "Sources: pmset -g batt, pmset -g therm, system_profiler SPPowerDataType. Die temperature and fan RPM need privileged access (powermetrics) and are not read.");
    });
}

/// Per-app battery use: live energy impact plus recorded share over recent days.
fn energy_card(ui: &mut Ui, c: &Ctx) {
    let level = c.level;
    card(ui, |ui| {
        section(ui, Icon::Battery, level.pick("Which apps use the battery?", "Energy impact by app", "Energy impact by process (top POWER column)"));
        let mut by: std::collections::HashMap<String, f32> = std::collections::HashMap::new();
        for e in &c.slow.energy {
            *by.entry(e.name.clone()).or_default() += e.power;
        }
        let mut live: Vec<(String, f32)> = by.into_iter().collect();
        live.sort_by(|a, b| b.1.total_cmp(&a.1));
        if live.is_empty() {
            if cfg!(target_os = "linux") {
                dim(ui, "Linux does not report energy use per program, so none is shown (and none is guessed). The whole computer's draw in watts is on Details → Power and battery, and Investigate → \"What is draining the battery?\" says what is busy while the draw is high.");
            } else {
                dim(ui, "Measuring... (the system needs a few seconds to estimate energy use).");
            }
        }
        let mx = live.first().map(|x| x.1).unwrap_or(1.0).max(1.0);
        for (n, p) in live.iter().take(if level == Level::Beginner { 5 } else { 8 }) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(n).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(match level {
                        Level::Beginner => RichText::new(if *p > 20.0 { "using a lot" } else if *p > 5.0 { "moderate" } else { "light" }).color(if *p > 20.0 { c_warn() } else { c_dim() }),
                        _ => mono(format!("{:.1}", p)),
                    });
                });
            });
            bar(ui, p / mx, if *p > 20.0 { c_warn() } else { c_accent() }, 6.0);
        }
        let week = c.usage.recent(7);
        if !week.energy.is_empty() {
            ui.add_space(S2);
            small_caps(ui, level.pick("Over the last few days", "Share of energy over recorded days", "Integrated energy share (recorded days)"));
            let total: f64 = week.energy.values().sum::<f64>().max(1.0);
            let mut v: Vec<(&String, &f64)> = week.energy.iter().collect();
            v.sort_by(|a, b| b.1.total_cmp(a.1));
            for (n, s) in v.iter().take(6) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(n.as_str()).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(mono(format!("{:.0}%", **s / total * 100.0))));
                });
            }
        }
        ui.add_space(S1);
        dim(ui, level.pick(
            "A higher score means the app drains the battery faster.",
            "Energy impact is a relative score from the system (CPU, GPU, wakeups, I/O), not milliwatts.",
            "From `top -o power`; integrated over time as score x seconds and normalised to a share. It is a model, not a measurement.",
        ));
    });
}
