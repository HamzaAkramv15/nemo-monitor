//! The hub: what the window reads. One thread ticks the recorder every few seconds, keeps the latest readings, and (when the person has turned recording on)
//! writes them to the history file; without recording the history of this window lives in memory, so the charts still work while it is open. The window feeds
//! it what only the window knows (the busiest programs, the desktop's health, the system's crash records); the hub never blocks the window: it only
//! swaps a few vectors under a lock.

use crate::metric::{now_ms, Fs, Metric};
use crate::recorder::Recorder;
use crate::store::Store;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Hub {
    /// the newest readings, all collectors
    pub latest: Vec<Metric>,
    /// the hardware facts (read once)
    pub facts: Vec<crate::collect::hw::Fact>,
    pub ticks: u64,
    /// how long the last tick took (the monitor's own cost is part of what it shows)
    pub last_tick_ms: u64,
    /// the busiest programs (name, percent of a core) and (name, bytes), fed by the window
    pub top_cpu: Vec<(String, f32)>,
    pub top_mem: Vec<(String, u64)>,
    /// to be applied on the next tick
    pending_health: Option<crate::nemo::Fetched>,
    pending_crashes: Option<Vec<crate::data::CrashReport>>,
    /// recording to the history file, or in memory only
    pub recording: bool,
    pub store_note: Option<String>,
    /// the history, shared with the recorder (the window queries it for charts and the timeline)
    pub store: Option<Arc<Mutex<Store>>>,
}

pub type HubRef = Arc<Mutex<Hub>>;

impl Hub {
    pub fn feed_procs(&mut self, cpu: Vec<(String, f32)>, mem: Vec<(String, u64)>) {
        self.top_cpu = cpu;
        self.top_mem = mem;
    }
    pub fn feed_slow(&mut self, health: Option<crate::nemo::Fetched>, crashes: Option<Vec<crate::data::CrashReport>>) {
        if health.is_some() {
            self.pending_health = health;
        }
        if crashes.is_some() {
            self.pending_crashes = crashes;
        }
    }
}

/// the top programs as history metrics: the eight biggest in memory and the five busiest, named by program
pub fn proc_metrics(cpu: &[(String, f32)], mem: &[(String, u64)], at: u64) -> Vec<Metric> {
    use crate::metric::Unit;
    let mut v = vec![];
    for (n, b) in mem.iter().take(8) {
        v.push(Metric::ok(format!("proc.mem.{}", crate::collect::slug(n)), format!("{n} · memory"), *b as f64, Unit::Bytes, "sysinfo", at).every(60_000));
    }
    for (n, c) in cpu.iter().take(5) {
        v.push(Metric::ok(format!("proc.cpu.{}", crate::collect::slug(n)), format!("{n} · processor"), *c as f64, Unit::Percent, "sysinfo", at).every(60_000));
    }
    v
}

pub struct Options {
    pub fs: Fs,
    /// the history file, used when recording is on
    pub path: std::path::PathBuf,
    pub record: Arc<AtomicBool>,
    pub every_ms: u64,
    pub keep_days: i64,
}

/// one pass: tick, publish; also the part of the thread that is testable without a thread. Returns the recorder so a caller can look at its store.
pub fn pass(hub: &HubRef, rec: &mut Recorder, procs_every_ms: u64, last_procs_ms: &mut u64) {
    let t0 = std::time::Instant::now();
    let at = now_ms();
    let (health, crashes, cpu, mem) = {
        let mut h = hub.lock().unwrap();
        (h.pending_health.take(), h.pending_crashes.take(), h.top_cpu.clone(), h.top_mem.clone())
    };
    let mut all = rec.tick(at);
    if at.saturating_sub(*last_procs_ms) >= procs_every_ms && (!cpu.is_empty() || !mem.is_empty()) {
        let p = proc_metrics(&cpu, &mem, at);
        let _ = rec.store.lock().unwrap().append(&p);
        *last_procs_ms = at;
    }
    if health.is_some() || crashes.is_some() {
        rec.slow(at, health.as_ref(), crashes.as_deref().unwrap_or(&[]));
    }
    all.retain(|m| m.id != "");
    let mut h = hub.lock().unwrap();
    h.latest = all;
    h.ticks += 1;
    h.last_tick_ms = t0.elapsed().as_millis() as u64;
}

/// start the thread. `ctx_repaint` is called after every tick.
pub fn spawn(hub: HubRef, o: Options, repaint: Option<Arc<dyn Fn() + Send + Sync>>) {
    std::thread::Builder::new()
        .name("nemo-monitor-hub".into())
        .spawn(move || {
            let mut rec = Recorder::new(Store::in_memory(), o.fs.clone());
            rec.keep_days = o.keep_days;
            hub.lock().unwrap().store = Some(rec.store.clone());
            hub.lock().unwrap().facts = crate::collect::hw::collect(&o.fs);
            let mut on_file = false;
            let mut last_procs = 0u64;
            loop {
                let want = o.record.load(Ordering::Relaxed);
                if want != on_file {
                    // switch the history between the file and memory: the old readings of this window are not copied (the file starts where recording began)
                    let (store, aside) = if want { Store::open(&o.path, now_ms() as i64) } else { (Store::in_memory(), None) };
                    *rec.store.lock().unwrap() = store;
                    on_file = want;
                    let mut h = hub.lock().unwrap();
                    h.recording = want;
                    h.store_note = aside.map(|p| format!("The history file was damaged and was replaced; the old one is kept as {}", p.display()));
                }
                pass(&hub, &mut rec, 60_000, &mut last_procs);
                if on_file {
                    crate::history::touch_window();
                }
                if let Some(r) = &repaint {
                    r();
                }
                std::thread::sleep(std::time::Duration::from_millis(o.every_ms));
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    #[test]
    fn a_pass_publishes_the_readings_and_writes_the_busiest_programs_once_a_minute() {
        let fs = tree("hub", &[("proc/loadavg", "1.00 1.00 1.00 1/1 1\n"), ("proc/meminfo", "MemTotal: 1000 kB\nMemAvailable: 400 kB\n")]);
        let hub: HubRef = Arc::new(Mutex::new(Hub::default()));
        hub.lock().unwrap().feed_procs(vec![("firefox".into(), 120.0)], vec![("firefox".into(), 2_000_000_000), ("Web Content".into(), 900_000_000)]);
        let mut rec = Recorder::new(Store::in_memory(), fs);
        let mut last = 0u64;
        pass(&hub, &mut rec, 60_000, &mut last);
        let h = hub.lock().unwrap();
        assert_eq!(h.ticks, 1);
        assert!(h.latest.iter().any(|m| m.id == "mem.used_pct" && m.value == Some(60.0)));
        drop(h);
        assert!(rec.store.lock().unwrap().ids().unwrap().iter().any(|i| i == "proc.mem.firefox"));
        assert!(rec.store.lock().unwrap().ids().unwrap().iter().any(|i| i == "proc.mem.web_content"), "names become safe ids");
        assert!(rec.store.lock().unwrap().ids().unwrap().iter().any(|i| i == "proc.cpu.firefox"));
        let n = rec.store.lock().unwrap().series("proc.mem.firefox", 0, i64::MAX, 100).unwrap().len();
        pass(&hub, &mut rec, 60_000, &mut last);
        assert_eq!(rec.store.lock().unwrap().series("proc.mem.firefox", 0, i64::MAX, 100).unwrap().len(), n, "not again within the minute");
        assert_eq!(hub.lock().unwrap().ticks, 2);
    }

    #[test]
    fn what_the_window_feeds_is_applied_once() {
        let fs = tree("hub2", &[("proc/loadavg", "1.00 1.00 1.00 1/1 1\n")]);
        let hub: HubRef = Arc::new(Mutex::new(Hub::default()));
        let crash = crate::data::CrashReport { when: String::new(), epoch: 100, kind: crate::data::CrashKind::AppCrash, process: "obs".into(), headline: "obs crashed".into(), plain: "p".into(), details: vec![], path: String::new() };
        hub.lock().unwrap().feed_slow(None, Some(vec![crash]));
        let mut rec = Recorder::new(Store::in_memory(), fs);
        let mut last = 0;
        pass(&hub, &mut rec, 60_000, &mut last);
        assert_eq!(rec.store.lock().unwrap().events(0, i64::MAX).unwrap().len(), 1);
        pass(&hub, &mut rec, 60_000, &mut last);
        assert_eq!(rec.store.lock().unwrap().events(0, i64::MAX).unwrap().len(), 1, "taken, not applied twice");
    }

    #[test]
    fn proc_metrics_name_programs_safely_and_cap_the_count() {
        let mem: Vec<(String, u64)> = (0..20).map(|i| (format!("p{i}"), 1000 - i as u64)).collect();
        let cpu: Vec<(String, f32)> = (0..20).map(|i| (format!("c{i}"), i as f32)).collect();
        let v = proc_metrics(&cpu, &mem, 5);
        assert_eq!(v.iter().filter(|m| m.id.starts_with("proc.mem.")).count(), 8);
        assert_eq!(v.iter().filter(|m| m.id.starts_with("proc.cpu.")).count(), 5);
        assert!(proc_metrics(&[("a/b c".into(), 1.0)], &[], 1)[0].id == "proc.cpu.a_b_c");
    }
}
