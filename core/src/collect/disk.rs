//! Disks: IOPS, throughput, **latency** (how long a request waits), utilisation and queue depth, from two readings of `/proc/diskstats`; the drive's
//! model and kind from sysfs; its health from `smartctl -j` when the person may run it (it needs permission: a `denied` state with the fix, not an empty box).

use super::slug;
use crate::metric::{from_state, Fs, Metric, State, Unit};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stat {
    pub reads: u64,
    pub read_sectors: u64,
    pub read_ms: u64,
    pub writes: u64,
    pub write_sectors: u64,
    pub write_ms: u64,
    /// milliseconds the device spent doing I/O (utilisation)
    pub io_ms: u64,
    /// weighted milliseconds in the queue (queue depth)
    pub weighted_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub at_ms: u64,
    pub devices: HashMap<String, Stat>,
}

/// `/proc/diskstats`: only the devices `keep` accepts (whole disks), by name
pub fn parse_diskstats(t: &str, keep: &dyn Fn(&str) -> bool) -> HashMap<String, Stat> {
    let mut m = HashMap::new();
    for l in t.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 14 || !keep(f[2]) {
            continue;
        }
        let n = |i: usize| f[i].parse::<u64>().unwrap_or(0);
        m.insert(f[2].to_string(), Stat { reads: n(3), read_sectors: n(5), read_ms: n(6), writes: n(7), write_sectors: n(9), write_ms: n(10), io_ms: n(12), weighted_ms: n(13) });
    }
    m
}

/// the rates between two readings of one device over `dt_ms`
#[derive(Clone, Debug, PartialEq)]
pub struct Rates {
    pub read_iops: f64,
    pub write_iops: f64,
    pub read_bps: f64,
    pub write_bps: f64,
    /// None when no request of that kind happened (a latency of nothing is not 0 ms)
    pub read_lat_ms: Option<f64>,
    pub write_lat_ms: Option<f64>,
    pub util_pct: f64,
    pub queue: f64,
}

pub fn rates(a: &Stat, b: &Stat, dt_ms: u64) -> Option<Rates> {
    if dt_ms == 0 || b.reads < a.reads || b.writes < a.writes {
        return None; // no time passed, or the counters restarted (a device came back)
    }
    let s = dt_ms as f64 / 1000.0;
    let (dr, dw) = ((b.reads - a.reads) as f64, (b.writes - a.writes) as f64);
    Some(Rates {
        read_iops: dr / s,
        write_iops: dw / s,
        read_bps: (b.read_sectors - a.read_sectors) as f64 * 512.0 / s,
        write_bps: (b.write_sectors - a.write_sectors) as f64 * 512.0 / s,
        read_lat_ms: (dr > 0.0).then(|| (b.read_ms - a.read_ms) as f64 / dr),
        write_lat_ms: (dw > 0.0).then(|| (b.write_ms - a.write_ms) as f64 / dw),
        util_pct: ((b.io_ms - a.io_ms) as f64 / dt_ms as f64 * 100.0).min(100.0),
        queue: (b.weighted_ms - a.weighted_ms) as f64 / dt_ms as f64,
    })
}

/// the readings of every disk; `prev` is the last raw sample, the new one is returned
pub fn collect(fs: &Fs, prev: Option<&Raw>, at: u64) -> (Vec<Metric>, Raw) {
    let whole: Vec<String> = fs.list("sys/block").into_iter().filter(|n| !n.starts_with("loop") && !n.starts_with("ram") && !n.starts_with("zram") && !n.starts_with("dm-")).collect();
    let mut v = vec![];
    let text = match fs.read("proc/diskstats") {
        Ok(t) => t,
        Err(st) => return (vec![from_state("disk.io", "Disk activity", Unit::PerSec, "proc/diskstats", st, at)], Raw { at_ms: at, devices: HashMap::new() }),
    };
    let now = parse_diskstats(&text, &|n| whole.iter().any(|w| w == n));
    for dev in &whole {
        let label = fs.read(&format!("sys/block/{dev}/device/model")).unwrap_or_else(|_| dev.clone());
        let id = |what: &str| format!("disk.{}.{what}", slug(dev));
        let r = prev.and_then(|p| Some((p.devices.get(dev)?, now.get(dev)?, at.saturating_sub(p.at_ms)))).and_then(|(a, b, dt)| rates(a, b, dt));
        match r {
            Some(r) => {
                v.push(Metric::ok(id("read_bps"), format!("{label} · read"), r.read_bps, Unit::BytesPerSec, "proc/diskstats", at));
                v.push(Metric::ok(id("write_bps"), format!("{label} · write"), r.write_bps, Unit::BytesPerSec, "proc/diskstats", at));
                v.push(Metric::ok(id("read_iops"), format!("{label} · reads"), r.read_iops, Unit::PerSec, "proc/diskstats", at));
                v.push(Metric::ok(id("write_iops"), format!("{label} · writes"), r.write_iops, Unit::PerSec, "proc/diskstats", at));
                for (k, name, lat) in [("read_lat_ms", "read wait", r.read_lat_ms), ("write_lat_ms", "write wait", r.write_lat_ms)] {
                    match lat {
                        Some(x) => v.push(Metric::ok(id(k), format!("{label} · {name}"), x, Unit::Millis, "proc/diskstats", at)),
                        None => v.push(Metric::gone(id(k), format!("{label} · {name}"), Unit::Millis, "proc/diskstats", "no request of that kind in this interval", at)),
                    }
                }
                v.push(Metric::ok(id("util_pct"), format!("{label} · busy"), r.util_pct, Unit::Percent, "proc/diskstats", at));
                v.push(Metric::ok(id("queue"), format!("{label} · requests waiting"), r.queue, Unit::Count, "proc/diskstats", at));
            }
            None => v.push(Metric::gone(id("util_pct"), format!("{label} · busy"), Unit::Percent, "proc/diskstats", "needs two readings: wait one interval", at)),
        }
        // what kind of drive it is
        if let Ok(rot) = fs.num(&format!("sys/block/{dev}/queue/rotational")) {
            v.push(Metric::word(id("kind"), format!("{label} · kind"), if rot == 0.0 { "solid-state" } else { "spinning disk" }, "sys/block/queue/rotational", at));
        }
        if let Ok(sectors) = fs.num(&format!("sys/block/{dev}/size")) {
            v.push(Metric::ok(id("size"), format!("{label} · size"), sectors * 512.0, Unit::Bytes, "sys/block/size", at));
        }
    }
    (v, Raw { at_ms: at, devices: now })
}

/// `smartctl -j -H -A` (and `-a` for NVMe): the verdict, the temperature, the wear and the hours; the parts a drive does not report are left out
pub fn parse_smart(json: &str, dev: &str, at: u64) -> Vec<Metric> {
    let Ok(j) = serde_json::from_str::<serde_json::Value>(json) else { return vec![] };
    let id = |w: &str| format!("disk.{}.smart.{w}", slug(dev.rsplit('/').next().unwrap_or(dev)));
    let mut v = vec![];
    if let Some(p) = j.pointer("/smart_status/passed").and_then(|x| x.as_bool()) {
        v.push(Metric::word(id("verdict"), format!("{dev} · health verdict"), if p { "passed" } else { "FAILING" }, "smartctl", at));
    }
    if let Some(t) = j.pointer("/temperature/current").and_then(|x| x.as_f64()) {
        v.push(Metric::ok(id("temp"), format!("{dev} · temperature"), t, Unit::Celsius, "smartctl", at));
    }
    if let Some(u) = j.pointer("/nvme_smart_health_information_log/percentage_used").and_then(|x| x.as_f64()) {
        v.push(Metric::ok(id("wear_pct"), format!("{dev} · life used"), u, Unit::Percent, "smartctl nvme log", at));
    }
    if let Some(h) = j.pointer("/power_on_time/hours").and_then(|x| x.as_f64()) {
        v.push(Metric::ok(id("hours"), format!("{dev} · hours powered on"), h, Unit::Count, "smartctl", at));
    }
    v
}

/// ask smartctl about a device; a drive the person may not read gives a denied metric with the way to allow it
pub fn smart(dev: &str, at: u64) -> Vec<Metric> {
    let o = std::process::Command::new("smartctl").args(["-j", "-H", "-A", "-i", dev]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    let id = format!("disk.{}.smart.verdict", slug(dev.rsplit('/').next().unwrap_or(dev)));
    match o {
        Err(_) => vec![from_state(id, format!("{dev} · health verdict"), Unit::Text, "smartctl", State::Unavailable("smartmontools is not installed (sudo dnf install smartmontools)".into()), at)],
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            let denied = text.contains("Permission denied") || text.contains("Operation not permitted") || (o.status.code().unwrap_or(0) & 2 != 0 && text.contains("smartctl_open"));
            let parsed = parse_smart(&text, dev, at);
            if parsed.is_empty() && (denied || o.status.code().map(|c| c & 2 != 0).unwrap_or(false)) {
                vec![Metric::denied(id, format!("{dev} · health verdict"), Unit::Text, "smartctl", "reading a drive's health needs access to the device", format!("sudo setfacl -m u:$USER:r {dev}  (or run: sudo smartctl -H {dev})"), at)]
            } else if parsed.is_empty() {
                vec![from_state(id, format!("{dev} · health verdict"), Unit::Text, "smartctl", State::Unavailable("this drive does not report its health".into()), at)]
            } else {
                parsed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    fn st(reads: u64, rs: u64, rms: u64, writes: u64, ws: u64, wms: u64, io: u64, wt: u64) -> Stat {
        Stat { reads, read_sectors: rs, read_ms: rms, writes, write_sectors: ws, write_ms: wms, io_ms: io, weighted_ms: wt }
    }

    #[test]
    fn the_rates_between_two_readings_include_latency_utilisation_and_queue() {
        let a = st(1000, 0, 500, 2000, 0, 1000, 800, 900);
        let b = st(1200, 4096, 600, 2400, 8192, 1200, 1300, 1900);
        let r = rates(&a, &b, 2000).unwrap();
        assert_eq!((r.read_iops, r.write_iops), (100.0, 200.0));
        assert_eq!(r.read_bps, 4096.0 * 512.0 / 2.0);
        assert_eq!((r.read_lat_ms, r.write_lat_ms), (Some(0.5), Some(0.5)), "100 ms over 200 reads, 200 ms over 400 writes");
        assert_eq!(r.util_pct, 25.0, "500 ms busy of 2000");
        assert_eq!(r.queue, 0.5, "1000 weighted ms over 2000");
    }

    #[test]
    fn no_request_means_no_latency_and_restarted_counters_mean_no_rate() {
        let a = st(10, 0, 5, 10, 0, 5, 1, 1);
        let r = rates(&a, &st(10, 0, 5, 12, 8, 9, 3, 4), 1000).unwrap();
        assert_eq!(r.read_lat_ms, None, "no read happened: not 0 ms");
        assert!(r.write_lat_ms.is_some());
        assert!(rates(&a, &st(5, 0, 5, 10, 0, 5, 1, 1), 1000).is_none(), "the counter went down: the device came back");
        assert!(rates(&a, &a, 0).is_none());
    }

    #[test]
    fn diskstats_lines_are_parsed_and_partitions_filtered_out() {
        let t = "   8       0 sda 100 0 2000 50 200 0 4000 80 0 120 130 0 0 0 0\n   8       1 sda1 50 0 1000 20 100 0 2000 30 0 60 50 0 0 0 0\ngarbage\n";
        let m = parse_diskstats(t, &|n| n == "sda");
        assert_eq!(m.len(), 1);
        assert_eq!(m["sda"], st(100, 2000, 50, 200, 4000, 80, 120, 130));
        assert!(parse_diskstats("", &|_| true).is_empty());
    }

    #[test]
    fn the_collector_gives_rates_on_the_second_reading_and_the_model_and_kind() {
        let t1 = "259 0 nvme0n1 100 0 2000 50 200 0 4000 80 0 120 130 0 0 0 0\n259 1 nvme0n1p1 50 0 1000 20 100 0 2000 30 0 60 50 0 0 0 0\n";
        let t2 = "259 0 nvme0n1 200 0 4000 100 400 0 8000 160 0 240 260 0 0 0 0\n259 1 nvme0n1p1 50 0 1000 20 100 0 2000 30 0 60 50 0 0 0 0\n";
        let a = tree("disk1", &[("proc/diskstats", t1), ("sys/block/nvme0n1/device/model", "SAMSUNG MZVMA1T0HCLD\n"), ("sys/block/nvme0n1/queue/rotational", "0\n"), ("sys/block/nvme0n1/size", "2000000\n"), ("sys/block/zram0/size", "1\n")]);
        let (m1, raw) = collect(&a, None, 1000);
        assert!(m1.iter().any(|m| m.id == "disk.nvme0n1.util_pct" && m.value.is_none()), "the first reading has nothing to compare");
        assert_eq!(m1.iter().find(|m| m.id == "disk.nvme0n1.kind").unwrap().text.as_deref(), Some("solid-state"));
        assert!(m1.iter().all(|m| !m.id.contains("zram") && !m.id.contains("p1")), "only whole disks");
        let b = tree("disk2", &[("proc/diskstats", t2), ("sys/block/nvme0n1/device/model", "SAMSUNG MZVMA1T0HCLD\n")]);
        let (m2, _) = collect(&b, Some(&raw), 3000);
        let g = |id: &str| m2.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}")).value;
        assert_eq!(g("disk.nvme0n1.read_iops"), Some(50.0), "100 reads over 2 s");
        assert_eq!(g("disk.nvme0n1.read_lat_ms"), Some(0.5));
        assert_eq!(g("disk.nvme0n1.util_pct"), Some(6.0), "120 ms of 2000");
    }

    #[test]
    fn smart_json_gives_verdict_temperature_wear_and_hours_and_skips_what_is_missing() {
        let j = r#"{"smart_status":{"passed":true},"temperature":{"current":38},"nvme_smart_health_information_log":{"percentage_used":4},"power_on_time":{"hours":1234}}"#;
        let v = parse_smart(j, "/dev/nvme0n1", 1);
        let g = |id: &str| v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}")).clone();
        assert_eq!(g("disk.nvme0n1.smart.verdict").text.as_deref(), Some("passed"));
        assert_eq!(g("disk.nvme0n1.smart.temp").value, Some(38.0));
        assert_eq!(g("disk.nvme0n1.smart.wear_pct").value, Some(4.0));
        assert_eq!(g("disk.nvme0n1.smart.hours").value, Some(1234.0));
        let failing = parse_smart(r#"{"smart_status":{"passed":false}}"#, "/dev/sda", 1);
        assert_eq!(failing[0].text.as_deref(), Some("FAILING"));
        assert!(parse_smart("not json", "/dev/sda", 1).is_empty() && parse_smart("{}", "/dev/sda", 1).is_empty());
    }

    #[test]
    fn a_missing_diskstats_file_is_one_unavailable_metric() {
        let (v, _) = collect(&tree("disk3", &[]), None, 1);
        assert_eq!(v.len(), 1);
        assert!(!v[0].is_ok());
    }
}
