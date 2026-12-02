//! "Why is my computer slow right now?" - correlates CPU, memory, disk, heat and queueing into one
//! verdict with the evidence behind it and what was ruled out.

use std::collections::HashMap;

use crate::data::{ProcInfo, Slow, Snapshot};
use crate::diagnostics::top_by;
use crate::knowledge::{self, Kind};
use crate::level::{bytes, rate};
use crate::state::{History, Tab};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cause {
    Heat,
    Memory,
    Processor,
    BackgroundTask,
    DiskFull,
    DiskBusy,
    Queueing,
    Nothing,
}

#[derive(Clone, Debug)]
pub struct Why {
    pub cause: Cause,
    pub confidence: &'static str,
    pub headline: String,
    pub b: String,
    pub i: String,
    pub a: String,
    pub evidence: Vec<String>,
    pub culprit: Option<(String, u32)>,
    pub steps: Vec<String>,
    pub ruled_out: Vec<(String, bool)>,
    pub tab: Option<Tab>,
}

fn group_lead<'a>(s: &'a Snapshot, app: &str) -> Option<&'a ProcInfo> {
    s.procs.iter().filter(|p| p.app == app).max_by(|a, b| a.cpu.total_cmp(&b.cpu))
}

pub fn analyse(s: &Snapshot, slow: &Slow, h: &History) -> Why {
    let ncores = s.cores.len().max(1) as f32;
    let cpu = History::avg(&h.cpu, 10);
    let mem_pct = if s.mem_total > 0 { s.mem_used as f32 * 100.0 / s.mem_total as f32 } else { 0.0 };
    let swap_gb = s.swap_used as f32 / 1_073_741_824.0;
    let compressed = slow.vm.as_ref().map(|v| v.compressed * v.page_size).unwrap_or(0);
    let io = History::avg(&h.disk_w, 10) + History::avg(&h.disk_r, 10);
    let load_ratio = s.load.0 as f32 / ncores;
    let root = s.disks.iter().find(|d| d.mount == "/").or_else(|| s.disks.first());
    let free_pct = root.map(|d| d.avail as f32 * 100.0 / d.total.max(1) as f32).unwrap_or(100.0);
    let free_b = root.map(|d| d.avail).unwrap_or(0);

    let cpu_top = top_by(s, |p| p.cpu as f64, &|x| format!("{:.0}% of one core", x), 3);
    let mem_top = top_by(s, |p| p.mem as f64, &|x| bytes(x as u64), 3);
    let io_top = top_by(s, |p| (p.read_bps + p.write_bps) as f64, &|x| rate(x as u64), 3);
    let first = |v: &Vec<(String, String)>| v.first().cloned().unwrap_or_default();

    // ---- score each candidate cause (0-100)
    let heat = slow.speed_limit.filter(|l| *l < 100);
    let mut cands: Vec<(Cause, f32)> = vec![];
    if let Some(l) = heat {
        cands.push((Cause::Heat, 90.0 + (100 - l) as f32 / 4.0));
    }
    // the same interpretation as the Check-up: programs waiting, swap traffic or almost nothing left; swap that is only occupied counts for nothing
    let mem_v = crate::memstate::assess(&crate::memstate::MemInput {
        total: s.mem_total,
        available: s.mem_avail,
        swap_total: s.swap_total,
        swap_used: s.swap_used,
        pressure: crate::diagnostics::MemPressure { swap_out_bps: s.swap_out_bps.map(|_| History::avg(&h.swap_out, 30)), psi_some: s.psi_mem.map(|p| p.0), psi_full: s.psi_mem.map(|p| p.1) },
    });
    let mem_score = match mem_v.sev { crate::diagnostics::Sev::Bad => 88.0, crate::diagnostics::Sev::Warn => 70.0, _ => 0.0 };
    if mem_score > 0.0 {
        cands.push((Cause::Memory, mem_score));
    }
    let top_cpu_app = first(&cpu_top).0;
    let top_cpu_info = group_lead(s, &top_cpu_app).map(knowledge::describe);
    let is_background = top_cpu_info.as_ref().map(|i| matches!(i.kind, Kind::Background | Kind::System)).unwrap_or(false);
    if cpu > 55.0 {
        let sc = 55.0 + (cpu - 55.0) * 0.8;
        cands.push((if is_background { Cause::BackgroundTask } else { Cause::Processor }, sc));
    }
    if free_pct < 8.0 {
        cands.push((Cause::DiskFull, 60.0 + (8.0 - free_pct) * 3.0));
    }
    if io > 150e6 {
        cands.push((Cause::DiskBusy, 58.0));
    }
    if load_ratio > 1.5 && cpu < 55.0 {
        cands.push((Cause::Queueing, 50.0));
    }
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (cause, score) = cands.first().cloned().unwrap_or((Cause::Nothing, 0.0));
    let confidence = if cause == Cause::Nothing { "High" } else if score >= 80.0 { "High" } else if score >= 55.0 { "Medium" } else { "Low" };

    let mut why = Why { cause, confidence, headline: String::new(), b: String::new(), i: String::new(), a: String::new(), evidence: vec![], culprit: None, steps: vec![], ruled_out: vec![], tab: None };

    match cause {
        Cause::Heat => {
            let l = heat.unwrap_or(100);
            why.headline = format!("Your computer is too hot, so it is running at {}% speed.", l);
            why.b = "To protect itself from heat, your computer has slowed its processor down. Everything feels sluggish until it cools off.".into();
            why.i = format!("The thermal governor limits the CPU to {}% of normal speed. {} is currently the heaviest program, so it is adding to the heat.", l, top_cpu_app);
            why.a = format!("The processor clock is held at {}% of its hardware maximum (cpufreq and thermal-throttle counters). CPU 10 s mean {:.0}%, load {:.2}/core.", l, cpu, load_ratio);
            why.evidence.push(format!("Thermal speed limit is {}% (normal is 100%)", l));
            why.evidence.push(format!("CPU averaged {:.0}% over the last 10 s", cpu));
            why.steps = vec!["Put the computer on a hard, flat surface and keep the vents clear.".into(), format!("Quit {} or other heavy apps for a while.", top_cpu_app), "Avoid direct sunlight; give it a few minutes to cool.".into()];
            why.culprit = group_lead(s, &top_cpu_app).map(|p| (p.app.clone(), p.pid));
            why.tab = Some(Tab::Performance);
        }
        Cause::Memory => {
            let (n, v) = first(&mem_top);
            why.headline = format!("Memory is short, and {} is holding the most ({}).", n, v);
            why.b = format!("Your computer has run short of working memory: {}. That is the most likely reason it feels slow.", mem_v.reason);
            why.i = format!("{:.0}% of RAM is in use and {:.0}% is available; {}. {} holds {}.", mem_pct, mem_v.available_pct, mem_v.reason, n, v);
            why.a = format!("used {} / {} ({:.1}%), compressor {}, swap {} / {}. The biggest resident group is {} at {}; page-in/out latency on the SSD is what you feel.", bytes(s.mem_used), bytes(s.mem_total), mem_pct, bytes(compressed), bytes(s.swap_used), bytes(s.swap_total), n, v);
            why.evidence.push(format!("RAM in use: {:.0}% ({} of {})", mem_pct, bytes(s.mem_used), bytes(s.mem_total)));
            why.evidence.push(format!("Available without swapping: {:.0}%", mem_v.available_pct));
            if let Some(p) = s.psi_mem { why.evidence.push(format!("Programs waited for memory {:.0}% of the last 10 s", p.0)); }
            why.evidence.push(format!("Compressed memory: {}", bytes(compressed)));
            why.steps = vec![format!("Quit {} (or close some of its windows or tabs).", n), "Quit other apps you are not using.".into(), "Restart the computer if it has been on for a long time.".into()];
            why.culprit = group_lead(s, &n).map(|p| (p.app.clone(), p.pid));
            why.tab = Some(Tab::Performance);
        }
        Cause::Processor | Cause::BackgroundTask => {
            let (n, v) = first(&cpu_top);
            let info = group_lead(s, &n).map(knowledge::describe);
            if cause == Cause::BackgroundTask {
                let title = info.as_ref().map(|i| i.title.clone()).unwrap_or(n.clone());
                why.headline = format!("A the system background task ({}) is using the processor. It should finish by itself.", title);
                why.b = format!("{} is busy doing housekeeping work. This is normal and usually temporary; your computer may feel slower until it finishes.", title);
                why.steps = vec!["Leave the computer on and plugged in; this kind of task finishes on its own.".into(), "If it never calms down after a few hours, restart the computer.".into()];
            } else {
                why.headline = format!("{} is using most of the processor ({}).", n, v);
                why.b = format!("The app {} is working very hard and leaving little thinking power for everything else.", n);
                why.steps = vec![format!("Switch to {} and check what it is doing; finish or cancel the task.", n), format!("If it is stuck, quit {} from its menu or use End in Processes.", n)];
            }
            why.i = format!("CPU averaged {:.0}% over 10 s with load {:.2} per core. {} is using {}.", cpu, load_ratio, n, v);
            why.a = format!("10 s mean utilisation {:.1}% over {} logical cores; load {:.2}/{:.2}/{:.2}. Top group {}: {}. Others: {}.", cpu, s.cores.len(), s.load.0, s.load.1, s.load.2, n, v, cpu_top.iter().skip(1).map(|(a, b)| format!("{} {}", a, b)).collect::<Vec<_>>().join(", "));
            why.evidence.push(format!("CPU averaged {:.0}% over the last 10 s", cpu));
            for (a, b) in &cpu_top {
                why.evidence.push(format!("{} - {}", a, b));
            }
            why.culprit = group_lead(s, &n).map(|p| (p.app.clone(), p.pid));
            why.tab = Some(Tab::Processes);
        }
        Cause::DiskFull => {
            why.headline = format!("The drive is almost full ({} free), which slows everything down.", bytes(free_b));
            why.b = "When a drive is nearly full, your computer struggles to find room for temporary files and memory overflow, so it slows down.".into();
            why.i = format!("Only {:.0}% of the drive is free ({}). The system needs headroom for swap, caches and snapshots.", free_pct, bytes(free_b));
            why.a = format!("{} available of {} on {}. Copy-on-write file systems such as btrfs need free space to work, and snapshots keep the old data of deleted files.", bytes(free_b), root.map(|d| bytes(d.total)).unwrap_or_default(), root.map(|d| d.mount.clone()).unwrap_or_default());
            why.evidence.push(format!("Free space: {} ({:.1}%)", bytes(free_b), free_pct));
            why.steps = vec!["Open the Cleanup tab and review the biggest files and duplicates.".into(), "Move large files you rarely use to an external drive.".into()];
            why.tab = Some(Tab::Cleanup);
        }
        Cause::DiskBusy => {
            let (n, v) = first(&io_top);
            why.headline = format!("The drive is very busy ({}), mostly because of {}.", rate(io as u64), n);
            why.b = format!("A lot of data is being read or saved right now, mainly by {}. Anything else that needs the drive has to wait.", n);
            why.i = format!("Disk traffic averaged {} over 10 s. {} accounts for {}.", rate(io as u64), n, v);
            why.a = format!("Combined read+write {} (10 s mean, summed proc_pid_rusage deltas). Top: {}.", rate(io as u64), io_top.iter().map(|(a, b)| format!("{} {}", a, b)).collect::<Vec<_>>().join(", "));
            why.evidence.push(format!("Disk traffic: {}", rate(io as u64)));
            why.steps = vec![format!("Wait for {} to finish, or pause it.", n), "Avoid starting big copies or backups at the same time.".into()];
            why.culprit = group_lead(s, &n).map(|p| (p.app.clone(), p.pid));
            why.tab = Some(Tab::Storage);
        }
        Cause::Queueing => {
            why.headline = "Many programs are waiting for their turn, even though the processor is not maxed out.".into();
            why.b = "Lots of tasks are queued up. That usually means something is waiting on the drive or on another slow resource.".into();
            why.i = format!("Load is {:.2} per core while CPU is only {:.0}%. Tasks are queued but not computing.", load_ratio, cpu);
            why.a = format!("loadavg {:.2} with {:.0}% CPU suggests threads blocked in uninterruptible I/O or lock contention; check disk and swap activity (iostat, vmstat 1).", s.load.0, cpu);
            why.evidence.push(format!("Load per core: {:.2}", load_ratio));
            why.evidence.push(format!("CPU: {:.0}%", cpu));
            why.steps = vec!["Check the Storage tab for heavy disk activity.".into(), "Restart the app that feels slow.".into()];
            why.tab = Some(Tab::Storage);
        }
        Cause::Nothing => {
            why.headline = "Nothing unusual right now. Your computer looks healthy.".into();
            why.b = "The processor, memory, drive and heat are all in a normal range. If something still feels slow it is probably one specific app or website.".into();
            why.i = format!("CPU {:.0}%, RAM {:.0}%, free space {:.0}%, no thermal limit. The slowness is likely inside one app (or the network).", cpu, mem_pct, free_pct);
            why.a = format!("No resource shows saturation: CPU {:.1}% (10 s), load {:.2}/core, RAM {:.1}% with swap {}, I/O {}, thermal {}. Sample the specific app (`sample <pid>`) or test the network.", cpu, load_ratio, mem_pct, bytes(s.swap_used), rate(io as u64), heat.map(|l| format!("{}%", l)).unwrap_or("none".into()));
            why.steps = vec!["Try quitting and reopening the app that feels slow.".into(), "If it is a website or download, test your internet connection in the Network tab.".into()];
            why.tab = Some(Tab::Network);
        }
    }

    why.ruled_out = vec![
        (format!("Heat: {}", heat.map(|l| format!("slowing down to {}% speed", l)).unwrap_or("not too hot".into())), heat.is_none()),
        (format!("Processor: {:.0}% busy", cpu), cpu <= 55.0),
        (format!("Memory: {:.0}% used, {:.0}% available, {}", mem_pct, mem_v.available_pct, mem_v.reason), mem_score == 0.0),
        (format!("Drive space: {} free", bytes(free_b)), free_pct >= 8.0),
        (format!("Disk activity: {}", rate(io as u64)), io <= 150e6),
        (format!("Waiting queue: {:.2} per core", load_ratio), !(load_ratio > 1.5 && cpu < 55.0)),
    ];
    let _: HashMap<u8, u8> = HashMap::new();
    why
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(name: &str, cpu: f32, mem: u64) -> ProcInfo {
        ProcInfo { name: name.into(), app: name.into(), cpu, mem, pid: 10, ..Default::default() }
    }

    fn snap() -> Snapshot {
        Snapshot { cpu_total: 10.0, cores: vec![10.0; 8], mem_total: 16 << 30, mem_used: 6 << 30, mem_avail: 10 << 30, procs: vec![proc("Quiet", 1.0, 1 << 28)], ..Default::default() }
    }

    #[test]
    fn healthy_machine_has_no_culprit() {
        let w = analyse(&snap(), &Slow::default(), &History::default());
        assert_eq!(w.cause, Cause::Nothing);
    }

    #[test]
    fn names_the_cpu_hog() {
        let mut s = snap();
        s.procs = vec![proc("Renderer", 640.0, 1 << 30), proc("Quiet", 1.0, 1 << 28)];
        let mut h = History::default();
        for _ in 0..20 {
            h.cpu.push_back(92.0);
        }
        let w = analyse(&s, &Slow::default(), &h);
        assert_eq!(w.cause, Cause::Processor);
        assert!(w.headline.contains("Renderer"));
    }

    #[test]
    fn swap_that_is_only_occupied_is_not_a_reason_it_is_slow_but_waiting_for_memory_is() {
        let mut s = snap();
        s.swap_total = 8 << 30;
        s.swap_used = 6 << 30; // parked, nothing moving
        s.psi_mem = Some((0.0, 0.0));
        s.swap_out_bps = Some(0);
        assert_eq!(analyse(&s, &Slow::default(), &History::default()).cause, Cause::Nothing);
        s.psi_mem = Some((30.0, 5.0));
        let w = analyse(&s, &Slow::default(), &History::default());
        assert_eq!(w.cause, Cause::Memory);
        assert!(w.evidence.iter().any(|e| e.contains("waited for memory")), "{:?}", w.evidence);
    }

    #[test]
    fn heat_beats_everything_else() {
        let mut slow = Slow::default();
        slow.speed_limit = Some(60);
        let mut h = History::default();
        for _ in 0..20 {
            h.cpu.push_back(95.0);
        }
        let w = analyse(&snap(), &slow, &h);
        assert_eq!(w.cause, Cause::Heat);
    }
}
