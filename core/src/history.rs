//! Long-term memory: samples and per-app usage persisted on disk so Nemo Monitor can answer
//! "what slowed my computer down last night?" and "which app drains my battery?".
//!
//! Files (in the app data directory):
//!   samples.csv  one row per minute (system-wide numbers + the top CPU / memory app)
//!   usage.json   per-day totals: network bytes and energy score per app
//!   collector.lock  touched every minute by the optional background collector

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::data::{Slow, Snapshot};

pub fn epoch_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn dir() -> PathBuf {
    // a test or portable run can keep its files elsewhere
    if let Ok(d) = std::env::var("NEMO_MONITOR_DATA") {
        let p = PathBuf::from(d);
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    let p = if cfg!(target_os = "macos") {
        PathBuf::from(&home).join("Library/Application Support/Nemo Monitor")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var("APPDATA").unwrap_or(home)).join("Nemo Monitor")
    } else {
        PathBuf::from(&home).join(".local/share/nemo-monitor")
    };
    let _ = std::fs::create_dir_all(&p);
    p
}

/// "2026-11-12" in local time (falls back to a UTC day number when `date` is unavailable).
pub fn today_key() -> String {
    static CACHE: Mutex<Option<(u64, String)>> = Mutex::new(None);
    let now = epoch_now();
    if let Ok(mut c) = CACHE.lock() {
        if let Some((t, k)) = c.as_ref() {
            if now.saturating_sub(*t) < 300 {
                return k.clone();
            }
        }
        let key = Command::new("date")
            .arg("+%Y-%m-%d")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| s.len() == 10)
            .unwrap_or_else(|| format!("day-{}", now / 86400));
        *c = Some((now, key.clone()));
        return key;
    }
    format!("day-{}", now / 86400)
}

/// Local "YYYY-MM-DD HH:MM" for an epoch (used in reports and lists).
pub fn stamp(epoch: u64) -> String {
    let fmt = if cfg!(target_os = "macos") {
        Command::new("date").args(["-r", &epoch.to_string(), "+%Y-%m-%d %H:%M"]).output()
    } else {
        Command::new("date").args(["-d", &format!("@{}", epoch), "+%Y-%m-%d %H:%M"]).output()
    };
    fmt.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|| format!("epoch {}", epoch))
}

// ------------------------------------------------------------------ samples

#[derive(Clone, Default, Debug)]
pub struct Sample {
    pub ts: u64,
    pub cpu: f32,
    pub mem: f32,
    pub swap_mb: f32,
    pub disk_w: f32,
    pub disk_r: f32,
    pub net_rx: f32,
    pub net_tx: f32,
    pub load1: f32,
    pub battery: i32,
    pub limit: i32,
    pub top_cpu: String,
    pub top_cpu_pct: f32,
    pub top_mem: String,
    pub top_mem_mb: f32,
    /// memory pressure ("some", 10 s average) and swap-out bytes per second at that minute; negative: not recorded (older samples, or a kernel without them)
    pub psi: f32,
    pub swap_out: f32,
}

fn clean(s: &str) -> String {
    s.replace([',', '\n', '\r'], " ")
}

impl Sample {
    pub fn from_now(s: &Snapshot, slow: &Slow) -> Sample {
        let mut by_cpu: HashMap<&str, f32> = HashMap::new();
        let mut by_mem: HashMap<&str, u64> = HashMap::new();
        for p in &s.procs {
            *by_cpu.entry(p.app.as_str()).or_default() += p.cpu;
            *by_mem.entry(p.app.as_str()).or_default() += p.mem;
        }
        let tc = by_cpu.iter().max_by(|a, b| a.1.total_cmp(b.1));
        let tm = by_mem.iter().max_by_key(|a| *a.1);
        Sample {
            ts: epoch_now(),
            cpu: s.cpu_total,
            mem: if s.mem_total > 0 { s.mem_used as f32 * 100.0 / s.mem_total as f32 } else { 0.0 },
            swap_mb: s.swap_used as f32 / 1_048_576.0,
            disk_w: s.disk_write_bps as f32,
            disk_r: s.disk_read_bps as f32,
            net_rx: s.net_rx_bps as f32,
            net_tx: s.net_tx_bps as f32,
            load1: s.load.0 as f32,
            battery: slow.battery.as_ref().and_then(|b| b.percent).map(|p| p as i32).unwrap_or(-1),
            limit: slow.speed_limit.map(|l| l as i32).unwrap_or(100),
            top_cpu: tc.map(|(n, _)| clean(n)).unwrap_or_default(),
            top_cpu_pct: tc.map(|(_, v)| *v).unwrap_or(0.0),
            top_mem: tm.map(|(n, _)| clean(n)).unwrap_or_default(),
            top_mem_mb: tm.map(|(_, v)| *v as f32 / 1_048_576.0).unwrap_or(0.0),
            psi: s.psi_mem.map(|p| p.0).unwrap_or(-1.0),
            swap_out: s.swap_out_bps.map(|b| b as f32).unwrap_or(-1.0),
        }
    }

    fn to_csv(&self) -> String {
        format!(
            "{},{:.1},{:.1},{:.0},{:.0},{:.0},{:.0},{:.0},{:.2},{},{},{},{:.1},{},{:.0},{:.1},{:.0}\n",
            self.ts, self.cpu, self.mem, self.swap_mb, self.disk_w, self.disk_r, self.net_rx, self.net_tx, self.load1, self.battery, self.limit, self.top_cpu, self.top_cpu_pct, self.top_mem, self.top_mem_mb, self.psi, self.swap_out
        )
    }

    fn from_csv(l: &str) -> Option<Sample> {
        let f: Vec<&str> = l.trim().split(',').collect();
        if f.len() < 15 {
            return None;
        }
        Some(Sample {
            ts: f[0].parse().ok()?,
            cpu: f[1].parse().ok()?,
            mem: f[2].parse().ok()?,
            swap_mb: f[3].parse().ok()?,
            disk_w: f[4].parse().ok()?,
            disk_r: f[5].parse().ok()?,
            net_rx: f[6].parse().ok()?,
            net_tx: f[7].parse().ok()?,
            load1: f[8].parse().ok()?,
            battery: f[9].parse().ok()?,
            limit: f[10].parse().ok()?,
            top_cpu: f[11].to_string(),
            top_cpu_pct: f[12].parse().ok()?,
            top_mem: f[13].to_string(),
            top_mem_mb: f[14].parse().ok()?,
            // two columns were added later: an older row has fewer, and its pressure is simply unknown
            psi: f.get(15).and_then(|x| x.parse().ok()).unwrap_or(-1.0),
            swap_out: f.get(16).and_then(|x| x.parse().ok()).unwrap_or(-1.0),
        })
    }
}

impl Sample {
    /// was memory short at this minute: the shared definition (`memstate`), with the pressure of that minute when it was recorded
    pub fn short_of_memory(&self) -> bool {
        crate::memstate::sample_is_short_of_memory(self.mem, (self.psi >= 0.0).then_some(self.psi), (self.swap_out >= 0.0).then_some(self.swap_out))
    }
}

pub fn samples_path() -> PathBuf {
    dir().join("samples.csv")
}

pub fn append_sample(s: &Sample) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(samples_path()) {
        let _ = f.write_all(s.to_csv().as_bytes());
    }
}

/// Load samples newer than `keep_days`; also rewrites the file when it has grown large.
pub fn load_samples(keep_days: u64) -> Vec<Sample> {
    let Ok(txt) = std::fs::read_to_string(samples_path()) else { return vec![] };
    let cutoff = epoch_now().saturating_sub(keep_days * 86400);
    let v: Vec<Sample> = txt.lines().filter_map(Sample::from_csv).filter(|s| s.ts >= cutoff).collect();
    if txt.lines().count() > v.len() + 2000 {
        let body: String = v.iter().map(|s| s.to_csv()).collect();
        let _ = std::fs::write(samples_path(), body);
    }
    v
}

// ------------------------------------------------------------------ per-app usage

#[derive(Clone, Default, Debug)]
pub struct DayUsage {
    pub net: HashMap<String, (u64, u64)>,
    pub energy: HashMap<String, f64>,
}

#[derive(Clone, Default, Debug)]
pub struct UsageStore {
    pub days: BTreeMap<String, DayUsage>,
    pub dirty: bool,
}

impl UsageStore {
    pub fn load() -> UsageStore {
        let mut u = UsageStore::default();
        let Ok(txt) = std::fs::read_to_string(dir().join("usage.json")) else { return u };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { return u };
        if let Some(days) = v.get("days").and_then(|d| d.as_object()) {
            for (k, d) in days {
                let mut du = DayUsage::default();
                if let Some(n) = d.get("net").and_then(|x| x.as_object()) {
                    for (app, rt) in n {
                        let a = rt.as_array().cloned().unwrap_or_default();
                        du.net.insert(app.clone(), (a.first().and_then(|x| x.as_u64()).unwrap_or(0), a.get(1).and_then(|x| x.as_u64()).unwrap_or(0)));
                    }
                }
                if let Some(e) = d.get("energy").and_then(|x| x.as_object()) {
                    for (app, s) in e {
                        du.energy.insert(app.clone(), s.as_f64().unwrap_or(0.0));
                    }
                }
                u.days.insert(k.clone(), du);
            }
        }
        u
    }

    pub fn save(&mut self) {
        // keep two weeks
        while self.days.len() > 14 {
            let k = self.days.keys().next().cloned().unwrap();
            self.days.remove(&k);
        }
        let mut days = serde_json::Map::new();
        for (k, d) in &self.days {
            let net: serde_json::Map<String, serde_json::Value> = d.net.iter().map(|(a, (r, t))| (a.clone(), serde_json::json!([r, t]))).collect();
            let en: serde_json::Map<String, serde_json::Value> = d.energy.iter().map(|(a, s)| (a.clone(), serde_json::json!(s))).collect();
            days.insert(k.clone(), serde_json::json!({ "net": net, "energy": en }));
        }
        let _ = std::fs::write(dir().join("usage.json"), serde_json::json!({ "days": days }).to_string());
        self.dirty = false;
    }

    pub fn add_net(&mut self, app: &str, rx: u64, tx: u64) {
        if rx + tx == 0 {
            return;
        }
        let e = self.days.entry(today_key()).or_default().net.entry(app.to_string()).or_default();
        e.0 += rx;
        e.1 += tx;
        self.dirty = true;
    }

    pub fn add_energy(&mut self, app: &str, score_seconds: f64) {
        if score_seconds <= 0.0 {
            return;
        }
        *self.days.entry(today_key()).or_default().energy.entry(app.to_string()).or_default() += score_seconds;
        self.dirty = true;
    }

    /// Totals over the most recent `n` recorded days.
    pub fn recent(&self, n: usize) -> DayUsage {
        let mut out = DayUsage::default();
        for (_, d) in self.days.iter().rev().take(n) {
            for (a, (r, t)) in &d.net {
                let e = out.net.entry(a.clone()).or_default();
                e.0 += r;
                e.1 += t;
            }
            for (a, s) in &d.energy {
                *out.energy.entry(a.clone()).or_default() += s;
            }
        }
        out
    }
}

// ------------------------------------------------------------------ background collector

const AGENT_LABEL: &str = "local.tasklens.collector";

pub fn collector_lock() -> PathBuf {
    dir().join("collector.lock")
}

pub fn touch_collector_lock() {
    let _ = std::fs::write(collector_lock(), epoch_now().to_string());
}

pub fn window_lock() -> PathBuf {
    dir().join("window.lock")
}

/// the open window writes its heartbeat while it records, so the background recorder stays quiet
pub fn touch_window() {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(window_lock(), epoch_now().to_string());
}

pub fn window_open() -> bool {
    std::fs::read_to_string(window_lock()).ok().and_then(|t| t.trim().parse::<u64>().ok()).map(|t| epoch_now().saturating_sub(t) < 20).unwrap_or(false)
}

/// True when a background collector wrote its heartbeat in the last 3 minutes.
pub fn collector_running() -> bool {
    std::fs::read_to_string(collector_lock()).ok().and_then(|t| t.trim().parse::<u64>().ok()).map(|t| epoch_now().saturating_sub(t) < 180).unwrap_or(false)
}

fn agent_path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/LaunchAgents").join(format!("{}.plist", AGENT_LABEL))
}

fn unit_path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/systemd/user/nemo-monitor-collector.service")
}

/// the systemd user service that keeps the recorder running (Linux counterpart of the LaunchAgent)
pub fn collector_unit(exe: &str) -> String {
    format!("[Unit]\nDescription=Nemo Monitor background recording\n\n[Service]\nExecStart=\"{exe}\" --collect\nRestart=on-failure\nNice=10\nIOSchedulingClass=idle\n\n[Install]\nWantedBy=default.target\n")
}

pub fn collector_installed() -> bool {
    if cfg!(target_os = "linux") {
        return unit_path().exists();
    }
    cfg!(target_os = "macos") && agent_path().exists()
}

/// Installs a per-user LaunchAgent that runs `Nemo Monitor --collect` at login. Opt-in only.
/// the path of this program as it should be written into a service file. When the program was replaced while running (an update),
/// Linux reports the old path with " (deleted)" at the end: a service pointing there can never start.
pub fn real_exe(exe: std::path::PathBuf) -> std::path::PathBuf {
    match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(s) => std::path::PathBuf::from(s),
        None => exe,
    }
}

pub fn install_collector() -> Result<String, String> {
    let exe = real_exe(std::env::current_exe().map_err(|e| e.to_string())?);
    if cfg!(target_os = "linux") {
        let path = unit_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, collector_unit(&exe.display().to_string())).map_err(|e| e.to_string())?;
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).output();
        let o = Command::new("systemctl").args(["--user", "enable", "--now", "nemo-monitor-collector.service"]).output().map_err(|e| e.to_string())?;
        return if o.status.success() { Ok("Background recording is on. It starts at login and uses very little CPU.".into()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) };
    }
    if !cfg!(target_os = "macos") {
        return Err("Background recording is not available on this system.".into());
    }
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>--collect</string></array>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><true/>
<key>ProcessType</key><string>Background</string>
<key>LowPriorityIO</key><true/>
<key>Nice</key><integer>10</integer>
</dict></plist>
"#,
        label = AGENT_LABEL,
        exe = exe.display()
    );
    let path = agent_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, plist).map_err(|e| e.to_string())?;
    let uid = Command::new("id").arg("-u").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let _ = Command::new("launchctl").args(["bootstrap", &format!("gui/{}", uid), &path.to_string_lossy()]).output();
    Ok("Background recording is on. It starts at login and uses very little CPU.".into())
}

pub fn uninstall_collector() -> Result<String, String> {
    if cfg!(target_os = "linux") {
        let _ = Command::new("systemctl").args(["--user", "disable", "--now", "nemo-monitor-collector.service"]).output();
        let _ = std::fs::remove_file(unit_path());
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).output();
        let _ = std::fs::remove_file(collector_lock());
        return Ok("Background recording is off.".into());
    }
    let uid = Command::new("id").arg("-u").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let _ = Command::new("launchctl").args(["bootout", &format!("gui/{}/{}", uid, AGENT_LABEL)]).output();
    let _ = std::fs::remove_file(agent_path());
    let _ = std::fs::remove_file(collector_lock());
    Ok("Background recording is off.".into())
}

#[cfg(test)]
mod unit_tests {
    #[test]
    fn the_service_unit_runs_the_collector() {
        let u = super::collector_unit("/opt/nm/nemo-monitor");
        assert!(u.contains("ExecStart=\"/opt/nm/nemo-monitor\" --collect") && u.contains("WantedBy=default.target"));
    }
}

#[cfg(test)]
mod sample_tests {
    use super::*;

    #[test]
    fn old_rows_still_read_and_new_rows_keep_the_pressure() {
        let old = "1700000000,10.0,80.0,6000,0,0,0,0,1.00,90,100,firefox,12.0,firefox,900";
        let s = Sample::from_csv(old).unwrap();
        assert_eq!((s.psi, s.swap_out), (-1.0, -1.0));
        assert!(!s.short_of_memory(), "80 % used and 6 GB of swap parked is not slow memory (this used to be flagged)");
        let hot = Sample { mem: 80.0, psi: 25.0, swap_out: 0.0, ..s.clone() };
        assert!(hot.short_of_memory());
        let back = Sample::from_csv(&hot.to_csv()).unwrap();
        assert_eq!((back.psi, back.swap_out), (25.0, 0.0));
        let full = Sample { mem: 96.0, ..s };
        assert!(full.short_of_memory(), "almost nothing left, pressure unknown");
    }
}

#[cfg(test)]
mod exe_tests {
    #[test]
    fn a_replaced_program_is_not_written_into_the_service_as_deleted() {
        let p = |s: &str| super::real_exe(std::path::PathBuf::from(s));
        assert_eq!(p("/home/x/.local/bin/nemo-monitor (deleted)"), std::path::PathBuf::from("/home/x/.local/bin/nemo-monitor"));
        assert_eq!(p("/home/x/.local/bin/nemo-monitor"), std::path::PathBuf::from("/home/x/.local/bin/nemo-monitor"));
    }
}
