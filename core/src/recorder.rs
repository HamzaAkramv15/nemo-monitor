//! The recorder: one tick reads every collector, writes the numbers to the history, turns changes into events and, now and then, asks the desktop about its own
//! health and tidies the file. The window ticks every five seconds while it is open; the background recorder (a systemd user service) ticks once a minute and
//! stays quiet while a window is open, so the same second is never written twice. The costs of a tick are part of what the monitor shows.

use crate::collect::{cpu, disk, gpu, memory, net, power, sensors};
use crate::metric::{Fs, Metric};
use crate::store::{Event, Store};
use std::sync::{Arc, Mutex};

pub struct Recorder {
    /// shared with the window, which draws charts from it
    pub store: Arc<Mutex<Store>>,
    fs: Fs,
    cpu_raw: Option<cpu::Raw>,
    disk_raw: Option<disk::Raw>,
    net_raw: Option<net::Raw>,
    gpu_prev: gpu::Prev,
    last_ac: Option<f64>,
    last_throttle: Option<f64>,
    last_health_ms: i64,
    last_tidy_ms: i64,
    last_crash_ms: i64,
    /// keep this many days (the setting)
    pub keep_days: i64,
}

fn find<'a>(v: &'a [Metric], id: &str) -> Option<&'a Metric> {
    v.iter().find(|m| m.id == id && m.is_ok())
}

impl Recorder {
    pub fn new(store: Store, fs: Fs) -> Recorder {
        Recorder { store: Arc::new(Mutex::new(store)), fs, cpu_raw: None, disk_raw: None, net_raw: None, gpu_prev: Default::default(), last_ac: None, last_throttle: None, last_health_ms: 0, last_tidy_ms: 0, last_crash_ms: 0, keep_days: 365 }
    }

    /// read the fast collectors and write them; returns what was read (for the screens). Events from changes are written too.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Metric> {
        let at = now_ms;
        let mut all: Vec<Metric> = vec![];
        let (c, craw) = cpu::collect(&self.fs, self.cpu_raw.as_ref(), at);
        self.cpu_raw = Some(craw);
        all.extend(c);
        all.extend(sensors::collect(&self.fs, at));
        all.extend(memory::collect(&self.fs, at));
        let (d, draw) = disk::collect(&self.fs, self.disk_raw.as_ref(), at);
        self.disk_raw = Some(draw);
        all.extend(d);
        all.extend(power::collect(&self.fs, at));
        let (n, nraw) = net::collect(&self.fs, self.net_raw.as_ref(), at);
        self.net_raw = Some(nraw);
        all.extend(n);
        all.extend(gpu::collect_with(&self.fs, at, &mut self.gpu_prev));
        let _ = self.store.lock().unwrap().append(&all);
        if let Some(m) = find(&all, "cpu.throttle.count") {
            let now = m.value.unwrap_or(0.0);
            if let Some(e) = crate::events::throttle(self.last_throttle, now, at as i64) {
                let _ = self.store.lock().unwrap().add_event(&e);
            }
            self.last_throttle = Some(now);
        }
        if let Some(m) = find(&all, "ac.online") {
            let now = m.value.unwrap_or(0.0);
            if let Some(e) = crate::events::power_source(self.last_ac, now, at as i64) {
                let _ = self.store.lock().unwrap().add_event(&e);
            }
            self.last_ac = Some(now);
        }
        // once an hour: thin the history
        if at as i64 - self.last_tidy_ms > 3_600_000 {
            let _ = self.store.lock().unwrap().tidy(at as i64, self.keep_days);
            self.last_tidy_ms = at as i64;
        }
        all
    }

    /// slower sources, called every few minutes: the desktop's health and resilience, the system's crash records
    pub fn slow(&mut self, now_ms: u64, health: Option<&crate::nemo::Fetched>, crashes: &[crate::data::CrashReport]) {
        let at = now_ms as i64;
        if let Some(f) = health {
            if let Ok(h) = &f.health {
                let rows: Vec<(String, String, String, String, String)> = h.findings.iter().map(|x| (x.id.clone(), match x.sev { crate::nemo::Sev::Info => "info", crate::nemo::Sev::Warning => "warning", crate::nemo::Sev::Error => "error" }.to_string(), x.what.clone(), x.why.clone(), x.fix.clone())).collect();
                let _ = self.store.lock().unwrap().record_findings(at, &rows);
                self.last_health_ms = at;
            }
            if let Ok(r) = &f.resilience {
                for e in crate::events::from_resilience(r) {
                    let _ = self.store.lock().unwrap().add_event(&e);
                }
            }
        }
        if !crashes.is_empty() {
            for e in crate::events::from_crashes(crashes) {
                let _ = self.store.lock().unwrap().add_event(&e);
            }
            self.last_crash_ms = at;
        }
    }

    /// an event of the person's own making (a restore, a note)
    pub fn note(&self, e: &Event) {
        let _ = self.store.lock().unwrap().add_event(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    fn machine(throttle: &'static str, ac: &'static str) -> Fs {
        tree(
            "rec",
            &[
                ("proc/loadavg", "1.00 1.00 1.00 1/1 1\n"),
                ("proc/meminfo", "MemTotal: 1000 kB\nMemAvailable: 500 kB\n"),
                ("sys/devices/system/cpu/cpu0/thermal_throttle/core_throttle_count", throttle),
                ("sys/class/power_supply/ADP0/type", "Mains\n"),
                ("sys/class/power_supply/ADP0/online", ac),
            ],
        )
    }

    #[test]
    fn a_tick_writes_the_numbers_and_notices_heat_and_a_pulled_plug() {
        let mut r = Recorder::new(Store::in_memory(), machine("1\n", "1\n"));
        let all = r.tick(1_000_000);
        assert!(all.iter().any(|m| m.id == "mem.used_pct" && m.value == Some(50.0)));
        assert!(r.store.lock().unwrap().latest("mem.used_pct").unwrap().is_some(), "written to the history");
        assert!(r.store.lock().unwrap().events(0, i64::MAX).unwrap().is_empty(), "the first tick has nothing to compare with");
        r.fs = machine("4\n", "0\n");
        r.tick(1_005_000);
        let e = r.store.lock().unwrap().events(0, i64::MAX).unwrap();
        assert!(e.iter().any(|x| x.kind == "throttle" && x.title.contains("3 times")), "{e:?}");
        assert!(e.iter().any(|x| x.kind == "power" && x.title.contains("battery")));
        r.tick(1_010_000);
        assert_eq!(r.store.lock().unwrap().events(0, i64::MAX).unwrap().len(), 2, "no change, no new event");
    }

    #[test]
    fn the_slow_part_records_findings_and_the_shells_failures_once() {
        use crate::nemo::{Doctor, Exit, Fetched, Finding, Health, Resilience, Sev};
        let mut r = Recorder::new(Store::in_memory(), machine("0\n", "1\n"));
        let f = Fetched {
            health: Ok(Health { at: 1, findings: vec![Finding { id: "disk".into(), sev: Sev::Warning, what: "The disk is getting full".into(), why: "8 % free".into(), fix: "free space".into() }] }),
            doctor: Ok(Doctor { at: 1, problems: 0, sections: vec![] }),
            resilience: Ok(Resilience { at: 5, safe_mode: false, startup_ms: None, exits: vec![Exit { at: 50, code: 139 }], panics: vec![], snapshots: vec![], last_good: false, broken_files: vec![], session_units: String::new() }),
            took_ms: 1,
        };
        r.slow(100_000, Some(&f), &[]);
        r.slow(400_000, Some(&f), &[]);
        let e = r.store.lock().unwrap().events(0, i64::MAX).unwrap();
        assert_eq!(e.iter().filter(|x| x.kind == "finding").count(), 1, "seen twice, written once");
        assert_eq!(e.iter().filter(|x| x.kind == "shell").count(), 1, "the same exit read twice is one event");
        assert_eq!(r.store.lock().unwrap().finding_age("disk", 1_000_000), Some(900_000));
    }
}

#[cfg(test)]
mod cost {
    use super::*;

    /// the recorder reads real files on this machine: a pass must be cheap, or a monitor that is always running becomes the thing that slows the computer down
    #[test]
    fn a_pass_over_the_real_machine_is_cheap_and_the_history_stays_small() {
        let mut r = Recorder::new(Store::in_memory(), Fs::real());
        let _ = r.tick(1_000_000); // the first pass has no previous reading to difference against
        let t0 = std::time::Instant::now();
        let n = 20;
        for k in 1..=n {
            let _ = r.tick(1_000_000 + k * 5_000);
        }
        let per = t0.elapsed().as_millis() as f64 / n as f64;
        // 5 s between passes: 0.5 % of one core is 25 ms per pass, and the window-closed recorder runs once a minute (twelve times less often)
        assert!(per < 25.0, "a pass took {per:.1} ms on average (budget 25 ms)");
        let (readings, _) = r.store.lock().unwrap().count();
        assert!(readings > 0, "the passes were written down");
    }
}
