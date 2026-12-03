//! Whole-device check-up engine.
//!
//! Every check carries three explanations (plain / technical / expert), the measured
//! evidence with its source, the processes responsible, and fix steps.

use std::collections::HashMap;

use crate::data::{Slow, Snapshot};
use crate::icon::Icon;
use crate::level::{bytes, duration_words, rate};
use crate::state::{History, Tab};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Sev {
    Good,
    Note,
    Warn,
    Bad,
}

impl Sev {
    pub fn label(self) -> &'static str {
        match self {
            Sev::Good => "Good",
            Sev::Note => "Note",
            Sev::Warn => "Attention",
            Sev::Bad => "Problem",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Cat {
    Processor,
    Memory,
    Storage,
    Power,
    Network,
    System,
}

impl Cat {
    pub const ALL: [Cat; 6] = [Cat::Processor, Cat::Memory, Cat::Storage, Cat::Power, Cat::Network, Cat::System];

    pub fn name(self) -> &'static str {
        match self {
            Cat::Processor => "Processor",
            Cat::Memory => "Memory",
            Cat::Storage => "Storage",
            Cat::Power => "Power & heat",
            Cat::Network => "Network",
            Cat::System => "System",
        }
    }

    /// Everyday word for beginners.
    pub fn plain(self) -> &'static str {
        match self {
            Cat::Processor => "Speed",
            Cat::Memory => "Memory",
            Cat::Storage => "Storage",
            Cat::Power => "Battery & heat",
            Cat::Network => "Internet",
            Cat::System => "General",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Cat::Processor => Icon::Cpu,
            Cat::Memory => Icon::Memory,
            Cat::Storage => Icon::Storage,
            Cat::Power => Icon::Battery,
            Cat::Network => Icon::Network,
            Cat::System => Icon::System,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Metric {
    Cpu,
    Load,
    Mem,
    DiskWrite,
    NetRx,
}

#[derive(Clone, Debug)]
pub struct Ev {
    pub label: String,
    pub value: String,
    pub limit: String,
    pub source: &'static str,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub id: &'static str,
    pub cat: Cat,
    pub sev: Sev,
    pub title: String,
    /// One friendly sentence for tiles.
    pub short: String,
    pub b: String,
    pub i: String,
    pub a: String,
    pub steps: Vec<String>,
    pub tab: Option<Tab>,
    pub evidence: Vec<Ev>,
    pub offenders: Vec<(String, String)>,
    pub measured: String,
    pub normal: String,
    /// (value, warn, bad) as fractions of full scale for the threshold bar.
    pub bar: Option<(f32, f32, f32)>,
    pub metric: Option<Metric>,
    /// the exact thing the finding is about, when there is one
    pub target: Option<crate::state::Target>,
}

impl Check {
    fn new(id: &'static str, cat: Cat, sev: Sev, title: &str) -> Check {
        Check {
            id,
            cat,
            sev,
            title: title.into(),
            short: String::new(),
            b: String::new(),
            i: String::new(),
            a: String::new(),
            steps: vec![],
            tab: None,
            evidence: vec![],
            offenders: vec![],
            measured: String::new(),
            normal: String::new(),
            bar: None,
            metric: None,
            target: None,
        }
    }
    fn ev(mut self, label: &str, value: String, limit: &str, source: &'static str) -> Check {
        self.evidence.push(Ev { label: label.into(), value, limit: limit.into(), source });
        self
    }
}

/// User-tunable limits (Advanced diagnostics lets the user change them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    pub cpu_warn: f32,
    pub cpu_bad: f32,
    pub mem_warn: f32,
    pub mem_bad: f32,
    pub free_warn: f32,
    pub free_bad: f32,
    pub swap_warn_gb: f32,
    pub swap_bad_gb: f32,
    pub load_warn: f32,
    pub load_bad: f32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds { cpu_warn: 60.0, cpu_bad: 85.0, mem_warn: 75.0, mem_bad: 90.0, free_warn: 18.0, free_bad: 8.0, swap_warn_gb: 1.0, swap_bad_gb: 4.0, load_warn: 1.0, load_bad: 2.0 }
    }
}

pub fn top_by<F: Fn(&crate::data::ProcInfo) -> f64>(s: &Snapshot, key: F, fmt: &dyn Fn(f64) -> String, n: usize) -> Vec<(String, String)> {
    let mut by: HashMap<String, f64> = HashMap::new();
    for p in &s.procs {
        *by.entry(p.app.clone()).or_default() += key(p);
    }
    let mut v: Vec<(String, f64)> = by.into_iter().filter(|(_, x)| *x > 0.0).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.into_iter().take(n).map(|(a, x)| (a, fmt(x))).collect()
}

pub fn run(s: &Snapshot, slow: &Slow, h: &History, th: &Thresholds) -> Vec<Check> {
    let mut out: Vec<Check> = Vec::new();
    let ncores = s.cores.len().max(1) as f32;

    // ------------------------------------------------------------- processor
    let cpu30 = History::avg(&h.cpu, 30);
    let cpu300 = History::avg(&h.cpu, 300);
    let cpu_peak = History::max_of(&h.cpu, 0.0);
    let offenders = top_by(s, |p| p.cpu as f64, &|x| format!("{:.1}% of one core", x), 4);
    let top = offenders.first().map(|(a, _)| a.clone()).unwrap_or_else(|| "nothing in particular".into());
    let sev = if cpu30 >= th.cpu_bad { Sev::Bad } else if cpu30 >= th.cpu_warn { Sev::Warn } else { Sev::Good };
    let mut c = Check::new("cpu", Cat::Processor, sev, match sev {
        Sev::Bad => "The processor is maxed out",
        Sev::Warn => "The processor is busy",
        _ => "Processor load is normal",
    });
    c.short = match sev {
        Sev::Good => "Plenty of spare speed.".into(),
        _ => format!("Working hard, mostly because of {}.", top),
    };
    c.b = match sev {
        Sev::Good => "Your computer has plenty of spare thinking power. Nothing is slowing it down.".into(),
        Sev::Warn => format!("Your computer is working fairly hard right now, mostly because of {}. That's fine for short jobs like exporting a video.", top),
        _ => format!("Your computer has been working flat out for the last half minute, mostly because of {}. Everything may feel slow and the battery drains fast.", top),
    };
    c.i = format!("CPU use averaged {:.0}% over the last 30 s ({:.0}% over 5 min, peak {:.0}%). Anything under {:.0}% is normal; sustained use above {:.0}% means a program is monopolising the cores.", cpu30, cpu300, cpu_peak, th.cpu_warn, th.cpu_bad);
    c.a = format!("Mean utilisation over {} logical cores: 30 s = {:.1}%, 5 min = {:.1}%, max = {:.1}%. Load average (runnable tasks) {:.2}/{:.2}/{:.2}. Process CPU% is measured per core (100% = one core), so total demand can exceed 100. Profile a culprit with `sample <pid> 5` or Instruments > Time Profiler.", s.cores.len(), cpu30, cpu300, cpu_peak, s.load.0, s.load.1, s.load.2);
    c.steps = if sev == Sev::Good { vec![] } else { vec!["Open Processes and sort by CPU to see who is responsible.".into(), "Quit that app normally (from its own menu). If it is frozen, use End in Processes.".into(), "If it returns after a restart, check Startup & Services.".into()] };
    c.tab = if sev == Sev::Good { None } else { Some(Tab::Processes) };
    c = c.ev("CPU, 30 s mean", format!("{:.1}%", cpu30), &format!("< {:.0}%", th.cpu_warn), "sysinfo, 1 Hz samples")
        .ev("CPU, 5 min mean", format!("{:.1}%", cpu300), "-", "sysinfo history")
        .ev("CPU, peak", format!("{:.1}%", cpu_peak), "-", "sysinfo history")
        .ev("Logical cores", s.cores.len().to_string(), "-", "/proc/cpuinfo");
    c.offenders = offenders;
    c.target = c.offenders.first().map(|(n, _)| crate::state::Target::App { name: n.clone() });
    c.measured = format!("{:.0}% (30 s avg)", cpu30);
    c.normal = format!("below {:.0}%", th.cpu_warn);
    c.bar = Some((cpu30 / 100.0, th.cpu_warn / 100.0, th.cpu_bad / 100.0));
    c.metric = Some(Metric::Cpu);
    out.push(c);

    let ratio = s.load.0 as f32 / ncores;
    // a high load average with a mostly idle processor is not a queue for the processor: the average also counts tasks that wait for the disk or the network
    let idle_cpu = cpu30 < 30.0;
    let raw = if ratio >= th.load_bad { Sev::Bad } else if ratio >= th.load_warn { Sev::Warn } else { Sev::Good };
    let sev = if raw != Sev::Good && idle_cpu { Sev::Note } else { raw };
    let mut c = Check::new("load", Cat::Processor, sev, match (raw, idle_cpu) {
        (Sev::Good, _) => "Work queue is short",
        (_, true) => "Load average is high, but the processor is mostly idle",
        (Sev::Warn, _) => "Tasks are queuing for the processor",
        _ => "A long queue of tasks is waiting for the processor",
    });
    c.short = if sev == Sev::Good { "Nothing is waiting in line.".into() } else if idle_cpu { "Tasks wait for something other than the processor.".into() } else { "Programs are waiting for their turn.".into() };
    c.b = if sev == Sev::Good { "Programs get their turn on the processor straight away.".into() } else if idle_cpu { "The processor itself has plenty of room. The queue figure also counts programs that are waiting for the disk or the network, so it does not mean the processor is the problem.".into() } else { "More programs want the processor than it can serve at once, so some wait in line. This is why things stutter.".into() };
    c.i = format!("Load average is {:.2} (1 min) on {} cores, or {:.2} per core. Below 1.0 per core means no queueing; above it, tasks wait.", s.load.0, s.cores.len(), ratio);
    c.a = format!("loadavg {:.2} {:.2} {:.2}; normalised by {} logical cores = {:.2}. The system counts runnable plus uninterruptible threads (unlike Linux it excludes some I/O waits), so a high load with low CPU% suggests contention on a lock or I/O. Compare with `top -l 2 -n 0`.", s.load.0, s.load.1, s.load.2, s.cores.len(), ratio);
    c = c.ev("Load average 1/5/15", format!("{:.2} / {:.2} / {:.2}", s.load.0, s.load.1, s.load.2), "-", "getloadavg(3)")
        .ev("Per-core load", format!("{:.2}", ratio), &format!("< {:.1}", th.load_warn), "load / cores");
    c.measured = format!("{:.2} per core", ratio);
    c.normal = format!("below {:.1}", th.load_warn);
    c.bar = Some((ratio / 3.0, th.load_warn / 3.0, th.load_bad / 3.0));
    c.metric = Some(Metric::Load);
    c.tab = if sev == Sev::Good { None } else { Some(Tab::Performance) };
    out.push(c);

    // ------------------------------------------------------------------ memory
    let mem_pct = if s.mem_total > 0 { s.mem_used as f32 * 100.0 / s.mem_total as f32 } else { 0.0 };
    let _swap_gb = s.swap_used as f32 / 1_073_741_824.0;
    let compressed = slow.vm.as_ref().map(|v| v.compressed * v.page_size).unwrap_or(0);
    let offenders = top_by(s, |p| p.mem as f64, &|x| bytes(x as u64), 4);
    let top_mem = offenders.first().map(|(a, v)| format!("{} ({})", a, v)).unwrap_or_default();
    // the one shared interpretation of memory (crate::memstate): room left and programs waiting; the check below is the room, the swap check after it the waiting
    let press = MemPressure {
        swap_out_bps: if h.swap_out.is_empty() || s.swap_out_bps.is_none() { None } else { Some(History::avg(&h.swap_out, 30)) },
        psi_some: s.psi_mem.map(|p| p.0),
        psi_full: s.psi_mem.map(|p| p.1),
    };
    let mv = crate::memstate::assess(&crate::memstate::MemInput { total: s.mem_total, available: s.mem_avail, swap_total: s.swap_total, swap_used: s.swap_used, pressure: press });
    let sev = mv.capacity;
    let mut c = Check::new("memory", Cat::Memory, sev, match sev {
        Sev::Bad => "Almost no memory is left",
        Sev::Warn => "Very little memory is left",
        Sev::Note => "Memory is getting full",
        Sev::Good => "Memory is comfortable",
    });
    c.short = match sev { Sev::Good => "Plenty of room.".into(), Sev::Note => "Getting full, usually fine.".into(), _ => "Almost nothing left - may feel slow.".into() };
    c.b = match sev {
        Sev::Good => "There is plenty of free working space.".into(),
        Sev::Note => "Your computer is using most of its memory. The system fills spare memory on purpose to speed things up, so this only matters if things feel slow.".into(),
        _ => format!("Very little memory is left to start new things with. The biggest user is {}.", top_mem),
    };
    c.i = format!("{:.0}% of RAM is in use ({} of {}). Biggest holder: {}. High use is normal on this system because spare RAM caches files; the real warning is swap growing while the system feels slow.", mem_pct, bytes(s.mem_used), bytes(s.mem_total), top_mem);
    c.a = format!("Used {} / {} ({:.1}%), compressor {}, swap {} / {}. 'Used' here is total minus available (free + reclaimable inactive/file cache), so it already leaves out the file cache. Genuine pressure shows as programs waiting for memory (the kernel's pressure numbers) and sustained swap traffic (`vmstat 1`).", bytes(s.mem_used), bytes(s.mem_total), mem_pct, bytes(compressed), bytes(s.swap_used), bytes(s.swap_total));
    c.steps = if sev == Sev::Good { vec![] } else { vec!["Quit apps you are not using, especially browsers with many tabs.".into(), "Restart the biggest memory user.".into(), "If this happens daily, the computer may need more memory for your workload.".into()] };
    c.tab = if sev == Sev::Good { None } else { Some(Tab::Performance) };
    c = c.ev("RAM in use", format!("{} ({:.1}%)", bytes(s.mem_used), mem_pct), &format!("{:.0} % available", mv.available_pct).replace(&format!("{:.0} % available", mv.available_pct), "over 15 % available"), "sysinfo (total - available)")
        .ev("Compressed swap (zram)", bytes(compressed), "-", "/sys/block/zram0/mm_stat")
        .ev("Installed RAM", bytes(s.mem_total), "-", "/proc/meminfo");
    c.offenders = offenders;
    c.target = c.offenders.first().map(|(n, _)| crate::state::Target::App { name: n.clone() });
    c.measured = format!("{:.0}% used", mem_pct);
    c.normal = "over 15 % available".into();
    c.bar = Some((mem_pct / 100.0, 0.85, 0.96));
    c.metric = Some(Metric::Mem);
    out.push(c);

    // Swap that is merely occupied is normal on Linux: the kernel parks cold pages there on purpose. What says the computer is short of memory is swap in
    // ACTIVE use (pages going in and out, sustained) and programs waiting for memory (the kernel's own pressure numbers).
    let sev = mv.pressure;
    let mut c = Check::new("swap", Cat::Memory, sev, match sev {
        Sev::Good => "Memory is not under pressure",
        Sev::Note => "Memory is under a little pressure",
        _ => "The computer is short of memory",
    });
    let parked = if s.swap_used > 0 { format!(" {} is parked in swap, which is normal when nothing is moving in and out.", bytes(s.swap_used)) } else { String::new() };
    c.short = match sev { Sev::Good => "Nothing is waiting for memory.".into(), Sev::Note => "Now and then something waits for memory.".into(), _ => "Programs are waiting for memory.".into() };
    c.b = match sev {
        Sev::Good => format!("Nothing is waiting for memory.{parked}"),
        Sev::Note => "Now and then a program has to wait for memory. That is usually harmless.".to_string(),
        _ => "Programs are often waiting for memory, and the computer is moving data between memory and the drive. That makes everything feel slow.".to_string(),
    };
    c.i = format!("Waiting for memory (10 s): {}. Swapped out (30 s average): {}. Swap occupied: {} of {}.", press.psi_some.map(|p| format!("{p:.0} %")).unwrap_or_else(|| "not reported by this kernel".into()), press.swap_out_bps.map(|b| format!("{}/s", bytes(b as u64))).unwrap_or_else(|| "not measured".into()), bytes(s.swap_used), bytes(s.swap_total));
    c.a = format!("/proc/pressure/memory some avg10 = {}, full avg10 = {}; /proc/vmstat pswpout rate (30 s) = {}; swap occupied {} of {}. Occupancy alone is not pressure.", press.psi_some.map(|p| format!("{p:.1}")).unwrap_or_else(|| "n/a".into()), press.psi_full.map(|p| format!("{p:.1}")).unwrap_or_else(|| "n/a".into()), press.swap_out_bps.map(|b| format!("{b:.0} B/s")).unwrap_or_else(|| "n/a".into()), bytes(s.swap_used), bytes(s.swap_total));
    c = c.ev("Waiting for memory (some, 10 s)", press.psi_some.map(|p| format!("{p:.0} %")).unwrap_or_else(|| "n/a".into()), "< 10 %", "/proc/pressure/memory")
        .ev("Swapped out (30 s average)", press.swap_out_bps.map(|b| format!("{}/s", bytes(b as u64))).unwrap_or_else(|| "n/a".into()), "< 4 MB/s", "/proc/vmstat")
        .ev("Swap occupied", bytes(s.swap_used), "informational", "sysinfo");
    c.measured = press.psi_some.map(|p| format!("{p:.0} % waiting")).unwrap_or_else(|| "not measured".into());
    c.normal = "under 10 % waiting".into();
    c.bar = press.psi_some.map(|p| (p / 60.0, 10.0 / 60.0, 30.0 / 60.0));
    c.steps = if sev == Sev::Good { vec![] } else { vec!["Close the programs using the most memory (see Processes, sorted by memory).".into(), "If it happens often, the computer needs more memory, or a program is leaking.".into()] };
    c.tab = if sev == Sev::Good { None } else { Some(Tab::Performance) };
    out.push(c);

    // ----------------------------------------------------------------- storage
    let root = s.disks.iter().find(|d| d.mount == "/").or_else(|| s.disks.iter().find(|d| d.mount == "/System/Volumes/Data"));
    if let Some(d) = root {
        let free_pct = d.avail as f32 * 100.0 / d.total.max(1) as f32;
        let sev = if free_pct < th.free_bad || d.avail < 10 * 1_073_741_824 { Sev::Bad } else if free_pct < th.free_warn { Sev::Warn } else { Sev::Good };
        let mut c = Check::new("space", Cat::Storage, sev, match sev { Sev::Bad => "The drive is almost full", Sev::Warn => "Free space is getting low", _ => "Plenty of free storage" });
        c.short = format!("{} free.", crate::level::bytes_words(d.avail));
        c.b = match sev {
            Sev::Bad => format!("Only {} is left. A drive this full makes the computer slow and can make updates fail.", bytes(d.avail)),
            Sev::Warn => format!("{} is free. Plan to clear some space soon.", bytes(d.avail)),
            _ => format!("{} is free, which is comfortable.", bytes(d.avail)),
        };
        c.i = format!("{:.0}% free ({} of {}) on the main volume. Below {:.0}% free, the system struggles to find room for caches, snapshots and swap.", free_pct, bytes(d.avail), bytes(d.total), th.free_warn);
        c.a = format!("{} available of {} on {} ({}, {}). On btrfs, snapshots share space with the files they were taken from, so deleting files may not free space until old snapshots are removed (`btrfs subvolume list /`, `snapper list`).", bytes(d.avail), bytes(d.total), d.mount, d.fs, d.kind);
        c.steps = if sev == Sev::Good { vec![] } else { vec!["Empty the Trash and the Downloads folder.".into(), "Open Storage → Free up space to find big items.".into(), "Move photos and videos to an external drive or cloud storage.".into()] };
        c.tab = if sev == Sev::Good { None } else { Some(Tab::Storage) };
        c = c.ev("Free space", format!("{} ({:.1}%)", bytes(d.avail), free_pct), &format!("> {:.0}%", th.free_warn), "statfs via sysinfo")
            .ev("Volume size", bytes(d.total), "-", "statfs")
            .ev("File system", format!("{} / {}", d.fs, d.kind), "-", "sysinfo");
        c.measured = format!("{:.0}% free", free_pct);
        c.normal = format!("above {:.0}% free", th.free_warn);
        let used = 1.0 - free_pct / 100.0;
        c.bar = Some((used, 1.0 - th.free_warn / 100.0, 1.0 - th.free_bad / 100.0));
        out.push(c);
    }
    if let Some(dr) = slow.drives.first() {
        let ok = dr.smart.eq_ignore_ascii_case("verified");
        let na = dr.smart.is_empty() || dr.smart.to_lowercase().contains("not supported");
        let sev = if ok { Sev::Good } else if na { Sev::Note } else { Sev::Bad };
        let mut c = Check::new("health", Cat::Storage, sev, match sev { Sev::Good => "The drive reports itself healthy", Sev::Note => "Drive health is not reported", _ => "The drive reports a health problem" });
        c.short = match sev { Sev::Good => "Passed its self-check.".into(), Sev::Note => "The system can't read it.".into(), _ => "May be failing - back up!".into() };
        c.b = match sev {
            Sev::Good => "Your main drive passed the system's built-in health check.".into(),
            Sev::Note => "The system cannot read this drive's health report. That is normal for some drives and does not mean something is wrong.".into(),
            _ => "The system says your drive may be failing. Back up your files now.".into(),
        };
        c.i = format!("S.M.A.R.T. status: {}. Drive: {}.", if dr.smart.is_empty() { "not reported" } else { &dr.smart }, dr.media_name);
        c.a = format!("S.M.A.R.T. status = \"{}\"; media {}; bus {}; {}. 'Verified' only means no attribute crossed its failure threshold: it does not expose wear (percentage used), spare capacity or media errors. For NVMe wear use `smartctl -a` (smartmontools).", dr.smart, if dr.media_name.is_empty() { "unnamed" } else { &dr.media_name }, if dr.protocol.is_empty() { "unknown" } else { &dr.protocol }, match dr.solid_state { Some(true) => "solid-state", Some(false) => "spinning disk", None => "type unknown" });
        c.steps = match sev { Sev::Bad => vec!["Back up everything immediately (a copy to another drive).".into(), "Have the drive checked, and plan to replace it.".into()], Sev::Note => vec!["Keep a current backup regardless.".into()], _ => vec![] };
        c.tab = if sev == Sev::Good { None } else { Some(Tab::Storage) };
        c = c.ev("S.M.A.R.T. status", if dr.smart.is_empty() { "n/a".into() } else { dr.smart.clone() }, "Verified", "smartctl / sysfs")
            .ev("Interface", dr.protocol.clone(), "-", "sysfs")
            .ev("Capacity", bytes(dr.size), "-", "sysfs");
        c.measured = if dr.smart.is_empty() { "not reported".into() } else { dr.smart.clone() };
        c.normal = "Verified".into();
        out.push(c);
    }
    {
        let w30 = History::avg(&h.disk_w, 30);
        let offenders = top_by(s, |p| p.write_bps as f64, &|x| rate(x as u64), 4);
        let sev = if w30 > 150e6 { Sev::Note } else { Sev::Good };
        let mut c = Check::new("diskio", Cat::Storage, sev, if sev == Sev::Good { "Disk activity is calm" } else { "Heavy disk writing" });
        c.short = if sev == Sev::Good { "Drive isn't busy.".into() } else { "Something is saving a lot.".into() };
        c.b = if sev == Sev::Good { "The drive isn't being asked to do much right now.".into() } else { "Some program is saving a lot of data. That's normal for backups or big downloads, but constant heavy writing wears an SSD.".into() };
        c.i = format!("Disk writes averaged {} over the last 30 s (reads {}).", rate(w30 as u64), rate(History::avg(&h.disk_r, 30) as u64));
        c.a = format!("Write mean {} (30 s). Counters are per-process bytes written, summed each second, so they include page-cache writes that may not have reached the device yet.", rate(w30 as u64));
        c = c.ev("Write rate, 30 s mean", rate(w30 as u64), "< 150 MB/s", "proc_pid_rusage sum")
            .ev("Read rate, 30 s mean", rate(History::avg(&h.disk_r, 30) as u64), "-", "proc_pid_rusage sum");
        c.offenders = offenders;
        c.measured = rate(w30 as u64);
        c.normal = "below 150 MB/s sustained".into();
        c.metric = Some(Metric::DiskWrite);
        c.tab = if sev == Sev::Good { None } else { Some(Tab::Storage) };
        out.push(c);
    }

    // ------------------------------------------------------------------- power
    if let Some(b) = &slow.battery {
        let cond = b.condition.to_lowercase();
        let bad = !b.condition.is_empty() && !cond.contains("normal") && !cond.contains("good");
        let sev = if bad { Sev::Warn } else { Sev::Good };
        let mut c = Check::new("battery", Cat::Power, sev, if bad { "Battery condition needs attention" } else { "Battery is in good health" });
        c.short = if bad { "Not holding charge as well.".into() } else { "Holds charge well.".into() };
        c.b = if bad { format!("The system says your battery condition is \"{}\". It may not last as long as it used to.", b.condition) } else { "Your battery is healthy and should last as expected.".into() };
        c.i = format!("Condition: {}; maximum capacity {}; {} charge cycles.", if b.condition.is_empty() { "n/a" } else { &b.condition }, if b.max_capacity.is_empty() { "n/a" } else { &b.max_capacity }, b.cycles.map(|x| x.to_string()).unwrap_or("?".into()));
        c.a = format!("/sys/class/power_supply: cycle_count={:?}, condition={}, capacity lost={}. Most laptop batteries are rated for 300–1000 cycles before reaching 80% capacity. Charge now {:?}% ({}).", b.cycles, b.condition, b.max_capacity, b.percent, b.state);
        c.steps = if bad { vec!["Look at the battery wear on Performance → Power & heat.".into(), "Consider a battery service if it no longer lasts your day.".into()] } else { vec![] };
        c.tab = Some(Tab::Power);
        c = c.ev("Condition", b.condition.clone(), "Normal", "/sys/class/power_supply")
            .ev("Maximum capacity", b.max_capacity.clone(), "> 80%", "system_profiler")
            .ev("Charge cycles", b.cycles.map(|x| x.to_string()).unwrap_or("n/a".into()), "< 1000", "system_profiler");
        c.measured = if b.max_capacity.is_empty() { b.condition.clone() } else { b.max_capacity.clone() };
        c.normal = "Normal condition".into();
        out.push(c);
    } else {
        let mut c = Check::new("battery", Cat::Power, Sev::Good, "No battery to check");
        c.short = "Always plugged in.".into();
        c.b = "This computer has no battery, so there is nothing to wear out.".into();
        c.i = "No internal battery detected.".into();
        c.a = "/sys/class/power_supply has no battery.".into();
        out.push(c);
    }
    match slow.speed_limit {
        Some(l) => {
            let sev = if l < 100 { Sev::Warn } else { Sev::Good };
            let mut c = Check::new("thermal", Cat::Power, sev, if l < 100 { "The computer is slowing itself to cool off" } else { "No heat slowdown" });
            c.short = if l < 100 { format!("Running at {}% speed.", l) } else { "Cool enough for full speed.".into() };
            c.b = if l < 100 { format!("Your computer is running at only {}% of its speed because it is too hot.", l) } else { "Your computer is cool enough to run at full speed.".into() };
            c.i = format!("Thermal CPU speed limit: {}% of normal.", l);
            c.a = format!("Speed limit = {}% of the highest clock the hardware allows, from cpufreq and the thermal-throttle counters. Below 100 the processor is being held back (heat, power limit or the power profile).", l);
            c.steps = if l < 100 { vec!["Put the computer on a hard, flat surface or in the shade.".into(), "Close heavy apps.".into(), "Check for blocked vents.".into()] } else { vec![] };
            c.tab = if l < 100 { Some(Tab::Power) } else { None };
            c = c.ev("CPU speed limit", format!("{}%", l), "100%", "cpufreq / thermal_throttle");
            c.measured = format!("{}% speed", l);
            c.normal = "100%".into();
            out.push(c);
        }
        None => {}
    }

    // ----------------------------------------------------------------- network
    let active: Vec<_> = s.nets.iter().filter(|n| !n.name.starts_with("lo") && !n.ips.is_empty()).collect();
    let errs: u64 = s.nets.iter().map(|n| n.rx_err + n.tx_err).sum();
    let sev = if active.is_empty() { Sev::Warn } else { Sev::Good };
    let mut c = Check::new("link", Cat::Network, sev, if active.is_empty() { "No network connection" } else { "Network is connected" });
    c.short = if active.is_empty() { "Not connected.".into() } else { "Connected.".into() };
    c.b = if active.is_empty() { "Your computer doesn't seem to be connected to Wi-Fi or a cable right now.".into() } else { "You are connected to a network.".into() };
    c.i = format!("{} active interface(s): {}.", active.len(), active.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(", "));
    c.a = format!("Interfaces with addresses: {}. Excludes loopback. Traffic now: rx {} tx {}.", active.iter().map(|n| format!("{} {}", n.name, n.ips.first().cloned().unwrap_or_default())).collect::<Vec<_>>().join("; "), rate(s.net_rx_bps), rate(s.net_tx_bps));
    c.steps = if active.is_empty() { vec!["Open the network menu in the bar and join a network.".into()] } else { vec![] };
    c.tab = if active.is_empty() { Some(Tab::Network) } else { None };
    c = c.ev("Active interfaces", active.len().to_string(), ">= 1", "getifaddrs");
    c.measured = format!("{} active", active.len());
    c.normal = "at least one".into();
    c.metric = Some(Metric::NetRx);
    out.push(c);

    let sev = if errs > 100 { Sev::Warn } else { Sev::Good };
    let mut c = Check::new("neterr", Cat::Network, sev, if errs > 100 { "The network reports errors" } else { "No network errors" });
    c.short = if errs > 100 { "Connection hiccups.".into() } else { "Clean connection.".into() };
    c.b = if errs > 100 { "Your connection has had transmission errors, which cause slowdowns. Wi-Fi interference is the usual cause.".into() } else { "Your connection is clean: no signs of dropped or damaged data.".into() };
    c.i = format!("{} packet errors since boot across all interfaces.", errs);
    c.a = format!("Sum of ierrs + oerrs = {} since boot (netstat -i). A few are normal on Wi-Fi; a steady climb points to interference, a bad cable or a driver issue.", errs);
    c.steps = if errs > 100 { vec!["Move closer to the router.".into(), "Restart the router.".into()] } else { vec![] };
    c = c.ev("Packet errors (in+out)", errs.to_string(), "< 100", "getifaddrs counters");
    c.measured = format!("{} errors", errs);
    c.normal = "under 100".into();
    c.tab = if errs > 100 { Some(Tab::Network) } else { None };
    out.push(c);

    let mut listeners: Vec<(String, String)> = slow
        .conns
        .iter()
        .filter(|c| c.state == "LISTEN" && (c.local.starts_with('*') || c.local.starts_with("0.0.0.0")))
        .map(|c| (c.process.clone(), c.local.clone()))
        .collect();
    listeners.sort();
    listeners.dedup();
    let sev = if listeners.len() >= 6 { Sev::Note } else { Sev::Good };
    let mut c = Check::new("listeners", Cat::Network, sev, if sev == Sev::Good { "Few programs accept incoming connections" } else { "Several programs accept incoming connections" });
    c.short = format!("{} program door(s) open.", listeners.len());
    c.b = if sev == Sev::Good { "Only a few programs are waiting for others to connect to them. That is normal.".into() } else { "Several programs are listening for connections from other devices. That is normal for developer tools and sharing features, but worth knowing about.".into() };
    c.i = format!("{} listening sockets bound to all network interfaces (visible to your local network).", listeners.len());
    c.a = format!("{} LISTEN sockets on * or 0.0.0.0 (`ss -tlnp`, your own processes unless root). Services bound to localhost are not counted. The firewall (`firewall-cmd --list-all`) decides what the network can actually reach.", listeners.len());
    c = c.ev("Wildcard listeners", listeners.len().to_string(), "< 6", "ss -tln");
    c.offenders = listeners.iter().take(6).map(|(p, a)| (p.clone(), a.clone())).collect();
    c.measured = format!("{} listeners", listeners.len());
    c.normal = "under 6".into();
    c.tab = Some(Tab::Network);
    out.push(c);

    // ------------------------------------------------------------------ crashes
    {
        use crate::data::CrashKind;
        let week = crate::history::epoch_now().saturating_sub(7 * 86400);
        let recent: Vec<&crate::data::CrashReport> = slow.crashes.iter().filter(|c| c.epoch >= week && matches!(c.kind, CrashKind::AppCrash | CrashKind::Jetsam | CrashKind::KernelPanic)).collect();
        let panics = recent.iter().filter(|c| c.kind == CrashKind::KernelPanic).count();
        let jets = recent.iter().filter(|c| c.kind == CrashKind::Jetsam).count();
        let apps = recent.iter().filter(|c| c.kind == CrashKind::AppCrash).count();
        let sev = if panics >= 2 { Sev::Bad } else if panics == 1 { Sev::Warn } else if jets > 0 || apps >= 3 { Sev::Note } else { Sev::Good };
        let mut c = Check::new("crashes", Cat::System, sev, match sev { Sev::Good => "No recent crashes", Sev::Note => "Some apps crashed recently", _ => "The system crashed recently" });
        c.short = match sev { Sev::Good => "Stable this week.".into(), _ => format!("{} crash report(s) this week.", recent.len()) };
        c.b = match sev {
            Sev::Good => "Nothing has crashed in the last week. Your computer has been stable.".into(),
            Sev::Note => "A few apps crashed or were closed by the system in the last week. One-off crashes are normal; a pattern points at one app.".into(),
            _ => "Your computer restarted because of a serious problem in the last week. The History tab explains what failed.".into(),
        };
        c.i = format!("Last 7 days: {} kernel panic(s), {} memory kill(s), {} app crash(es).", panics, jets, apps);
        c.a = format!("DiagnosticReports (.ips) in the last 7 days: bug_type 210 (panic) = {}, 298 (jetsam) = {}, 309 (app crash) = {}. Last shutdown: {}.", panics, jets, apps, if slow.shutdown.plain.is_empty() { "unknown" } else { &slow.shutdown.plain });
        c.steps = if sev == Sev::Good { vec![] } else { vec!["Open History to read what each crash was.".into(), "If the same app keeps crashing, update or reinstall it.".into()] };
        c.tab = if sev == Sev::Good { None } else { Some(Tab::History) };
        c = c.ev("Kernel panics (7 d)", panics.to_string(), "0", "DiagnosticReports")
            .ev("Memory kills (7 d)", jets.to_string(), "0", "JetsamEvent reports")
            .ev("App crashes (7 d)", apps.to_string(), "< 3", "DiagnosticReports");
        let mut by: HashMap<String, usize> = HashMap::new();
        for r in &recent {
            *by.entry(r.process.clone()).or_default() += 1;
        }
        let mut bv: Vec<(String, usize)> = by.into_iter().collect();
        bv.sort_by_key(|x| std::cmp::Reverse(x.1));
        c.offenders = bv.into_iter().take(4).map(|(n, k)| (n, format!("{} report(s)", k))).collect();
        c.measured = format!("{} this week", recent.len());
        c.normal = "none".into();
        out.push(c);
    }

    // ------------------------------------------------------------------ system
    let sev = if s.uptime > 14 * 86400 { Sev::Note } else { Sev::Good };
    let mut c = Check::new("uptime", Cat::System, sev, if sev == Sev::Good { "Restarted recently" } else { "It has been a while since the last restart" });
    c.short = format!("On for {}.", duration_words(s.uptime));
    c.b = if sev == Sev::Good { format!("Your computer has been on for {}. That is healthy.", duration_words(s.uptime)) } else { format!("Your computer has been on for {}. A restart now and then clears small glitches and applies updates.", duration_words(s.uptime)) };
    c.i = format!("Uptime is {}. Pending OS updates and slow memory leaks accumulate over long uptimes.", duration_words(s.uptime));
    c.a = format!("Uptime {} s (boot at epoch {}). Kernel {}.", s.uptime, s.boot_time, s.kernel);
    c.steps = if sev == Sev::Good { vec![] } else { vec!["Save your work and restart the computer.".into()] };
    c = c.ev("Uptime", duration_words(s.uptime), "< 14 days", "/proc/uptime");
    c.measured = duration_words(s.uptime);
    c.normal = "under 14 days".into();
    out.push(c);

    let zombies = s.procs.iter().filter(|p| p.status.to_lowercase().contains("zombie")).count();
    let sev = if zombies > 0 { Sev::Note } else { Sev::Good };
    let mut c = Check::new("zombies", Cat::System, sev, if zombies > 0 { "Leftover (zombie) processes" } else { "No leftover processes" });
    c.short = if zombies > 0 { format!("{} leftover.", zombies) } else { "All tidy.".into() };
    c.b = if zombies > 0 { format!("{} finished program(s) were never fully cleaned up. They use no resources and vanish on restart.", zombies) } else { "No finished programs are lingering.".into() };
    c.i = format!("{} zombie process(es): finished children whose parent has not collected their exit status.", zombies);
    c.a = format!("{} processes in state Z. The parent has not called wait(2). Killing the parent (or it exiting) lets systemd (PID 1) reap them.", zombies);
    c = c.ev("Zombie processes", zombies.to_string(), "0", "process table");
    c.measured = zombies.to_string();
    c.normal = "0".into();
    c.tab = if zombies > 0 { Some(Tab::Processes) } else { None };
    // the first one, named by its number and its start time
    c.target = s.procs.iter().find(|p| p.status.to_lowercase().contains("zombie")).map(|p| crate::state::Target::Process { pid: p.pid, start_time: p.start_time, name: p.name.clone() });
    if let Some(p) = s.procs.iter().find(|p| p.status.to_lowercase().contains("zombie")) {
        c.offenders = s.procs.iter().filter(|p| p.status.to_lowercase().contains("zombie")).take(4).map(|p| (p.name.clone(), format!("pid {}, parent {}", p.pid, p.ppid.map(|x| x.to_string()).unwrap_or_else(|| "?".into())))).collect();
        let _ = p;
    }
    out.push(c);

    // the apps and services the person (or an administrator) added: the system's own are not theirs to tidy
    let third = slow.startup.iter().filter(|i| i.user_added && !i.disabled).count();
    let sev = if third > 20 { Sev::Note } else { Sev::Good };
    let mut c = Check::new("startup", Cat::System, sev, if sev == Sev::Good { "Startup list is tidy" } else { "A lot of apps and services start with you" });
    c.short = format!("{} of yours.", third);
    c.b = if sev == Sev::Good { "Only a handful of apps and services you added start with your computer.".into() } else { format!("{} apps and services you added start with your computer. Too many can slow down startup.", third) };
    c.i = format!("{} autostart entries and services of yours are switched on.", third);
    c.a = format!("{} enabled items that are user-added: ~/.config/autostart entries, and units under ~/.config/systemd or /etc/systemd (the system's own are not counted).", third);
    c = c.ev("Apps and services you added", third.to_string(), "< 20", "autostart + systemctl");
    c.measured = third.to_string();
    c.normal = "under 20".into();
    c.steps = if sev == Sev::Good { vec![] } else { vec!["Open Startup & Services and switch off what you no longer use.".into()] };
    c.tab = Some(Tab::Startup);
    out.push(c);

    // services in the failed state: found by the monitor itself, so the Check-up is right on a desktop that has no Nemo checks of its own
    let n_failed = slow.failed.len();
    let sev = if n_failed == 0 { Sev::Good } else { Sev::Note };
    let mut c = Check::new("services", Cat::System, sev, if n_failed == 0 { "No service has failed" } else { "Some services have failed" });
    c.short = if n_failed == 0 { "All services are running as they should.".into() } else { format!("{n_failed} failed.") };
    let names: Vec<String> = slow.failed.iter().take(3).map(|u| u.title.clone()).collect();
    c.b = if n_failed == 0 { "No background service is in a failed state.".into() } else { format!("{} background service(s) stopped with an error: {}. They are not running now.", n_failed, names.join(", ")) };
    c.i = format!("{n_failed} unit(s) in the failed state ({} of your own, {} of the computer's).", slow.failed.iter().filter(|u| u.user).count(), slow.failed.iter().filter(|u| !u.user).count());
    c.a = format!("`systemctl --failed` and `systemctl --user --failed`: {n_failed} unit(s); each has Result= and ExecMainStatus= from `systemctl show`, and the journal has what it said when it failed (`journalctl -u UNIT`).");
    c = c.ev("Failed services", n_failed.to_string(), "0", "systemctl --failed");
    c.measured = n_failed.to_string();
    c.normal = "0".into();
    c.steps = if n_failed == 0 { vec![] } else { vec!["Open Startup & Services: the failed ones are listed first, with the reason and what the journal says.".into(), "Switch off a startup entry you no longer need, or fix what the message says.".into()] };
    c.tab = if n_failed > 0 { Some(Tab::Startup) } else { None };
    c.target = slow.failed.first().map(|u| crate::state::Target::Service { unit: u.unit.clone(), user: u.user });
    out.push(c);

    out
}

/// What the kernel and the swap counters say about memory, averaged over a short window. `None` means "this system does not say", never zero.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MemPressure {
    /// bytes per second swapped out (30 s average)
    pub swap_out_bps: Option<f32>,
    /// percent of the last 10 s that some program waited for memory
    pub psi_some: Option<f32>,
    /// percent of the last 10 s that every program waited
    pub psi_full: Option<f32>,
}

/// The limits come from what they mean: stalls of 10 % of the time are visible to the person (the kernel documentation's own example of "some" pressure
/// that users notice); a "full" stall means nothing could run; several MB/s of sustained swap-out is the drive being used as memory, not parking.
pub fn memory_pressure_sev(p: &MemPressure) -> Sev {
    let mut sev = Sev::Good;
    let mut raise = |s: Sev| if s > sev { sev = s };
    if let Some(some) = p.psi_some {
        raise(if some >= 40.0 { Sev::Bad } else if some >= 10.0 { Sev::Warn } else if some >= 3.0 { Sev::Note } else { Sev::Good });
    }
    if let Some(full) = p.psi_full {
        raise(if full >= 15.0 { Sev::Bad } else if full >= 5.0 { Sev::Warn } else { Sev::Good });
    }
    if let Some(out) = p.swap_out_bps {
        raise(if out >= 32e6 { Sev::Bad } else if out >= 4e6 { Sev::Warn } else { Sev::Good });
    }
    sev
}

pub fn worst(f: &[Check]) -> Sev {
    f.iter().map(|x| x.sev).max().unwrap_or(Sev::Good)
}

pub fn worst_in(f: &[Check], cat: Cat) -> Sev {
    f.iter().filter(|x| x.cat == cat).map(|x| x.sev).max().unwrap_or(Sev::Good)
}

/// 0-100 health score: deductions per finding severity.
pub fn score(f: &[Check]) -> u32 {
    let mut s: i32 = 100;
    for c in f {
        s -= match c.sev {
            Sev::Bad => 22,
            Sev::Warn => 10,
            Sev::Note => 3,
            Sev::Good => 0,
        };
    }
    s.clamp(0, 100) as u32
}

/// One verdict for the whole app: Overview, Diagnostics and Check-up all read this, so the colour, the word, the number and the reasons cannot disagree.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub sev: Sev,
    pub score: u32,
    /// the word on the gauge, from the severity (never from the score alone)
    pub word: &'static str,
    pub head: &'static str,
    pub sub: String,
    /// the findings that cause it, worst first (at most two): (id, title, short)
    pub reasons: Vec<(&'static str, String, String)>,
    /// how many small things are only worth knowing
    pub notes: usize,
}

pub fn verdict(f: &[Check]) -> Verdict {
    let sev = worst(f);
    let mut bad: Vec<&Check> = f.iter().filter(|c| c.sev >= Sev::Warn).collect();
    bad.sort_by(|a, b| b.sev.cmp(&a.sev));
    let reasons: Vec<(&'static str, String, String)> = bad.iter().take(2).map(|c| (c.id, c.title.clone(), c.short.clone())).collect();
    let notes = f.iter().filter(|c| c.sev == Sev::Note).count();
    let (word, head, sub) = match sev {
        Sev::Good if notes == 0 => ("Healthy", "Your computer is healthy", "Everything we looked at is in a normal range.".to_string()),
        Sev::Good | Sev::Note => ("Fine", "Your computer is doing fine", format!("{notes} small thing(s) are worth knowing about. Nothing needs doing.")),
        Sev::Warn => ("Needs care", "Your computer needs a little care", format!("Because: {}.", reasons.iter().map(|r| r.1.to_lowercase()).collect::<Vec<_>>().join("; "))),
        Sev::Bad => ("Needs attention", "Your computer needs attention", format!("Because: {}.", reasons.iter().map(|r| r.1.to_lowercase()).collect::<Vec<_>>().join("; "))),
    };
    // the score is a summary of the same findings, and it never contradicts them: a warning keeps it under 90, a problem under 70
    let mut sc = score(f);
    match sev {
        Sev::Warn => sc = sc.min(89),
        Sev::Bad => sc = sc.min(69),
        _ => {}
    }
    Verdict { sev, score: sc, word, head, sub, reasons, notes }
}

#[cfg(test)]
mod verdict_tests {
    use super::*;

    #[test]
    fn swap_that_is_only_occupied_is_not_a_problem() {
        // 6 GB parked in swap, nothing moving, nobody waiting: normal Linux behaviour
        let p = MemPressure { swap_out_bps: Some(0.0), psi_some: Some(0.0), psi_full: Some(0.0) };
        assert_eq!(memory_pressure_sev(&p), Sev::Good);
    }

    #[test]
    fn real_pressure_is_detected_from_waiting_and_from_swap_traffic() {
        assert_eq!(memory_pressure_sev(&MemPressure { psi_some: Some(12.0), ..Default::default() }), Sev::Warn);
        assert_eq!(memory_pressure_sev(&MemPressure { psi_some: Some(55.0), ..Default::default() }), Sev::Bad);
        assert_eq!(memory_pressure_sev(&MemPressure { psi_full: Some(8.0), ..Default::default() }), Sev::Warn);
        assert_eq!(memory_pressure_sev(&MemPressure { swap_out_bps: Some(8e6), ..Default::default() }), Sev::Warn, "swap in active use");
        assert_eq!(memory_pressure_sev(&MemPressure { swap_out_bps: Some(50e6), ..Default::default() }), Sev::Bad);
        assert_eq!(memory_pressure_sev(&MemPressure { psi_some: Some(4.0), ..Default::default() }), Sev::Note, "now and then");
    }

    #[test]
    fn a_system_that_does_not_report_pressure_is_not_called_unhealthy() {
        assert_eq!(memory_pressure_sev(&MemPressure::default()), Sev::Good);
    }

    fn ck(id: &'static str, sev: Sev, title: &str) -> Check {
        let mut c = Check::new(id, Cat::Memory, sev, title);
        c.short = format!("{title}.");
        c
    }

    #[test]
    fn the_verdict_names_its_reasons_and_never_contradicts_the_score() {
        let f = vec![ck("a", Sev::Good, "Fine"), ck("b", Sev::Warn, "Memory use is high"), ck("c", Sev::Note, "Some note")];
        let v = verdict(&f);
        assert_eq!(v.sev, Sev::Warn);
        assert!(v.score <= 89, "a warning keeps the score out of the green band: {}", v.score);
        assert_eq!(v.word, "Needs care");
        assert_eq!(v.reasons.len(), 1);
        assert!(v.sub.contains("memory use is high"), "{}", v.sub);
        let healthy = verdict(&[ck("a", Sev::Good, "x")]);
        assert_eq!((healthy.sev, healthy.score, healthy.word), (Sev::Good, 100, "Healthy"));
        assert!(healthy.reasons.is_empty());
        let notes = verdict(&[ck("n", Sev::Note, "Drive health is not reported")]);
        assert_eq!(notes.sev, Sev::Note);
        assert_eq!(notes.word, "Fine", "a note is not a warning");
        let bad = verdict(&[ck("a", Sev::Bad, "Disk is full"), ck("b", Sev::Warn, "Memory use is high")]);
        assert!(bad.score <= 69);
        assert_eq!(bad.reasons[0].1, "Disk is full", "worst first");
    }
}
