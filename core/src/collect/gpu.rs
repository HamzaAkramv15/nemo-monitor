//! GPUs: which graphics devices are on the PCI bus, which one is awake, their load, clock, memory and temperature where the driver says. A hybrid laptop
//! has two: the dedicated one may be asleep (runtime-suspended) or switched off by the firmware (ASUS "Eco" mode). Both are **normal states**, shown as such, never
//! as an error, and a suspended card is never woken just to read it (no `nvidia-smi` while it sleeps).

use super::slug;
use crate::metric::{from_state, Fs, Metric, Unit};

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub pci: String,
    pub vendor: &'static str,
    pub driver: Option<String>,
    /// runtime power state: Some(true) active, Some(false) suspended, None unknown
    pub awake: Option<bool>,
    pub boot_vga: bool,
}

fn vendor_of(id: &str) -> &'static str {
    match id.trim().trim_start_matches("0x").to_lowercase().as_str() {
        "8086" => "intel",
        "10de" => "nvidia",
        "1002" | "1022" => "amd",
        _ => "other",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Integrated,
    Dedicated,
}

/// a graphics device described for a person: its name, whether it is the chip inside the processor or a separate card, and what state it is in
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub vendor: &'static str,
    pub kind: Kind,
    pub awake: Option<bool>,
    pub driver: Option<String>,
}

/// integrated or dedicated: an Intel chip is always in the processor; an NVIDIA chip is always a card; an AMD chip is a card when another graphics device is
/// also present and it is not the one the firmware booted on, otherwise it is the processor's own graphics
pub fn kind_of(g: &Gpu, all: &[Gpu]) -> Kind {
    match g.vendor {
        "intel" => Kind::Integrated,
        "nvidia" => Kind::Dedicated,
        "amd" if all.len() > 1 && !g.boot_vga => Kind::Dedicated,
        _ => Kind::Integrated,
    }
}

pub fn describe(fs: &Fs, pci_ids: &str) -> Vec<Info> {
    let all = scan(fs);
    all.iter()
        .map(|g| {
            let base = format!("sys/bus/pci/devices/{}", g.pci);
            let (v, d) = (fs.read(&format!("{base}/vendor")).unwrap_or_default(), fs.read(&format!("{base}/device")).unwrap_or_default());
            let name = crate::collect::hw::pci_name(pci_ids, &v, &d).map(|(vn, dn)| match dn { Some(dn) => dn, None => format!("{vn} graphics") }).unwrap_or_else(|| format!("{} graphics ({})", match g.vendor { "intel" => "Intel", "nvidia" => "NVIDIA", "amd" => "AMD", _ => "Graphics" }, g.pci));
            Info { id: format!("gpu.{}", slug(&g.pci)), name, vendor: g.vendor, kind: kind_of(g, &all), awake: g.awake, driver: g.driver.clone() }
        })
        .collect()
}

pub fn scan(fs: &Fs) -> Vec<Gpu> {
    let mut v = vec![];
    for d in fs.list("sys/bus/pci/devices") {
        let base = format!("sys/bus/pci/devices/{d}");
        if !fs.read(&format!("{base}/class")).is_ok_and(|c| c.trim_start_matches("0x").starts_with("03")) {
            continue;
        }
        let driver = std::fs::read_link(fs.path(&format!("{base}/driver"))).ok().and_then(|l| l.file_name().map(|n| n.to_string_lossy().to_string()));
        let awake = fs.read(&format!("{base}/power/runtime_status")).ok().map(|s| s == "active");
        v.push(Gpu { pci: d.clone(), vendor: vendor_of(&fs.read(&format!("{base}/vendor")).unwrap_or_default()), driver, awake, boot_vga: fs.read(&format!("{base}/boot_vga")).is_ok_and(|b| b == "1") });
    }
    v
}

/// `nvidia-smi --query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw --format=csv,noheader,nounits`
pub fn parse_nvidia(csv: &str) -> Option<(f64, f64, f64, f64, Option<f64>)> {
    let f: Vec<&str> = csv.lines().next()?.split(',').map(|x| x.trim()).collect();
    if f.len() < 4 {
        return None;
    }
    let n = |i: usize| f.get(i).and_then(|x| x.parse::<f64>().ok());
    Some((n(0)?, n(1)?, n(2)?, n(3)?, n(4)))
}

/// what the last pass saw, per graphics device: the render engine's idle-time counter (ms) and when it was read
pub type Prev = std::collections::HashMap<String, (u64, u64)>;

/// how busy an Intel render engine was between two readings of its RC6 residency counter (the time it spent in its deepest idle state): the engine is busy for the
/// rest of the time. An estimate, and said to be one: the real engine load needs `perf` or administrator rights.
pub fn busy_from_rc6(prev: (u64, u64), now: (u64, u64)) -> Option<f64> {
    let (dr, dt) = (now.0.checked_sub(prev.0)?, now.1.checked_sub(prev.1)?);
    if dt < 500 {
        return None;
    }
    Some((100.0 * (1.0 - dr as f64 / dt as f64)).clamp(0.0, 100.0))
}

pub fn collect(fs: &Fs, at: u64) -> Vec<Metric> {
    collect_with(fs, at, &mut Prev::new())
}

pub fn collect_with(fs: &Fs, at: u64, prev: &mut Prev) -> Vec<Metric> {
    let gpus = scan(fs);
    let mut v = vec![];
    for g in &gpus {
        let id = |w: &str| format!("gpu.{}.{w}", slug(&g.pci));
        let name = format!("{} graphics ({})", match g.vendor { "intel" => "Intel", "nvidia" => "NVIDIA", "amd" => "AMD", _ => "Other" }, g.pci);
        let dev = format!("sys/bus/pci/devices/{}", g.pci);
        match g.awake {
            Some(a) => v.push(Metric::ok(id("awake"), format!("{name} · awake"), if a { 1.0 } else { 0.0 }, Unit::Flag, "pci power/runtime_status", at)),
            None => v.push(from_state(id("awake"), format!("{name} · awake"), Unit::Flag, "pci power/runtime_status", crate::metric::State::Unavailable("no runtime power state".into()), at)),
        }
        // never read a card that sleeps: reading wakes it, and the battery pays
        if g.awake == Some(false) {
            continue;
        }
        match g.vendor {
            "amd" => {
                if let Ok(b) = fs.num(&format!("{dev}/gpu_busy_percent")) {
                    v.push(Metric::ok(id("busy_pct"), format!("{name} · busy"), b, Unit::Percent, "amdgpu gpu_busy_percent", at));
                }
                if let (Ok(u), Ok(t)) = (fs.num(&format!("{dev}/mem_info_vram_used")), fs.num(&format!("{dev}/mem_info_vram_total"))) {
                    v.push(Metric::ok(id("vram_used"), format!("{name} · video memory used"), u, Unit::Bytes, "amdgpu mem_info_vram_used", at));
                    v.push(Metric::ok(id("vram_total"), format!("{name} · video memory"), t, Unit::Bytes, "amdgpu mem_info_vram_total", at));
                }
            }
            "intel" => {
                // the render clock of the first card that has it (i915: gt_cur_freq_mhz; xe/new i915: gt/gt0/rps_cur_freq_mhz)
                let card = fs.list(&format!("{dev}/drm")).into_iter().find(|c| c.starts_with("card"));
                if let Some(c) = &card {
                    // idle residency: busy = the share of time not spent in the deepest idle state
                    for rel in [format!("{dev}/drm/{c}/gt/gt0/rc6_residency_ms"), format!("{dev}/drm/{c}/power/rc6_residency_ms")] {
                        if let Ok(ms) = fs.num(&rel) {
                            let now = (ms as u64, at);
                            if let Some(b) = prev.get(&g.pci).and_then(|p| busy_from_rc6(*p, now)) {
                                v.push(Metric::ok(id("busy_pct"), format!("{name} · busy (estimated)"), b, Unit::Percent, "drm rc6 residency", at).estimated());
                            }
                            prev.insert(g.pci.clone(), now);
                            break;
                        }
                    }
                    for rel in [format!("{dev}/drm/{c}/gt/gt0/rps_act_freq_mhz"), format!("{dev}/drm/{c}/gt_act_freq_mhz")] {
                        if let Ok(f) = fs.num(&rel) {
                            if f > 0.0 {
                                v.push(Metric::ok(id("freq_act_mhz"), format!("{name} · actual clock"), f, Unit::Megahertz, "drm gt act freq", at));
                            }
                            break;
                        }
                    }
                }
                if let Some(c) = card {
                    for rel in [format!("{dev}/drm/{c}/gt_max_freq_mhz"), format!("{dev}/drm/{c}/gt/gt0/rps_max_freq_mhz")] {
                        if let Ok(f) = fs.num(&rel) {
                            v.push(Metric::ok(id("freq_max_mhz"), format!("{name} · highest clock allowed"), f, Unit::Megahertz, "drm gt max freq", at));
                            break;
                        }
                    }
                    for rel in [format!("{dev}/drm/{c}/gt_cur_freq_mhz"), format!("{dev}/drm/{c}/gt/gt0/rps_cur_freq_mhz")] {
                        if let Ok(f) = fs.num(&rel) {
                            v.push(Metric::ok(id("freq_mhz"), format!("{name} · clock"), f, Unit::Megahertz, "drm gt freq", at));
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
        // the card's own thermometer
        for h in fs.list(&format!("{dev}/hwmon")) {
            if let Ok(t) = fs.num(&format!("{dev}/hwmon/{h}/temp1_input")) {
                if t > 0.0 {
                    v.push(Metric::ok(id("temp"), format!("{name} · temperature"), t / 1000.0, Unit::Celsius, "hwmon temp1_input", at));
                    break;
                }
            }
        }
    }
    // the dedicated card, in words: present and awake, asleep, off by the firmware, or none at all
    let dedicated = gpus.iter().find(|g| matches!(g.vendor, "nvidia") || (g.vendor == "amd" && gpus.len() > 1));
    let eco = fs.read("sys/devices/platform/asus-nb-wmi/dgpu_disable").ok();
    let word = match (dedicated, eco.as_deref()) {
        (Some(g), _) => match (g.driver.is_some(), g.awake) {
            (false, _) => "present, but no driver is bound to it".to_string(),
            (true, Some(false)) => "present and asleep to save power (it wakes when a program needs it)".to_string(),
            _ => "present and awake".to_string(),
        },
        (None, Some("1")) => "switched off by the laptop's firmware (Eco mode): normal, it saves battery".to_string(),
        _ => "this computer has no dedicated graphics card".to_string(),
    };
    v.push(Metric::word("gpu.dedicated", "Dedicated graphics card", word, "pci, asus-nb-wmi", at));
    v
}

/// the NVIDIA card's load, only when it is on the bus, has a driver and is awake
pub fn nvidia(g: &Gpu, at: u64) -> Vec<Metric> {
    if g.vendor != "nvidia" || g.driver.is_none() || g.awake != Some(true) {
        return vec![];
    }
    let o = std::process::Command::new("nvidia-smi").args(["--query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw", "--format=csv,noheader,nounits"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    let id = |w: &str| format!("gpu.{}.{w}", slug(&g.pci));
    match o.ok().filter(|o| o.status.success()).and_then(|o| parse_nvidia(&String::from_utf8_lossy(&o.stdout))) {
        Some((u, mu, mt, t, p)) => {
            let mut v = vec![
                Metric::ok(id("busy_pct"), "NVIDIA graphics · busy", u, Unit::Percent, "nvidia-smi", at),
                Metric::ok(id("vram_used"), "NVIDIA graphics · video memory used", mu * 1024.0 * 1024.0, Unit::Bytes, "nvidia-smi", at),
                Metric::ok(id("vram_total"), "NVIDIA graphics · video memory", mt * 1024.0 * 1024.0, Unit::Bytes, "nvidia-smi", at),
                Metric::ok(id("temp"), "NVIDIA graphics · temperature", t, Unit::Celsius, "nvidia-smi", at),
            ];
            if let Some(p) = p {
                v.push(Metric::ok(id("power_w"), "NVIDIA graphics · power", p, Unit::Watt, "nvidia-smi", at));
            }
            v
        }
        None => vec![Metric::gone(id("busy_pct"), "NVIDIA graphics · busy", Unit::Percent, "nvidia-smi", "nvidia-smi is not installed or did not answer", at)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    #[test]
    fn this_laptop_with_the_dedicated_card_off_reads_as_off_not_as_an_error() {
        let fs = tree(
            "gpu1",
            &[
                ("sys/bus/pci/devices/0000:00:02.0/class", "0x030000\n"),
                ("sys/bus/pci/devices/0000:00:02.0/vendor", "0x8086\n"),
                ("sys/bus/pci/devices/0000:00:02.0/power/runtime_status", "active\n"),
                ("sys/bus/pci/devices/0000:00:02.0/boot_vga", "1\n"),
                ("sys/bus/pci/devices/0000:00:02.0/drm/card1/gt_cur_freq_mhz", "350\n"),
                ("sys/bus/pci/devices/0000:00:1f.3/class", "0x040300\n"),
                ("sys/devices/platform/asus-nb-wmi/dgpu_disable", "1\n"),
            ],
        );
        let v = collect(&fs, 1);
        let d = v.iter().find(|m| m.id == "gpu.dedicated").unwrap();
        assert!(d.is_ok(), "off by the firmware is a normal state");
        assert!(d.shown().contains("switched off by the laptop's firmware"), "{}", d.shown());
        assert_eq!(v.iter().find(|m| m.id == "gpu.0000_00_02_0.freq_mhz").unwrap().value, Some(350.0));
        assert_eq!(scan(&fs).len(), 1, "an audio device is not a graphics card");
    }

    #[test]
    fn a_sleeping_dedicated_card_is_reported_asleep_and_not_woken_to_be_read() {
        let fs = tree(
            "gpu2",
            &[
                ("sys/bus/pci/devices/0000:00:02.0/class", "0x030000\n"),
                ("sys/bus/pci/devices/0000:00:02.0/vendor", "0x8086\n"),
                ("sys/bus/pci/devices/0000:01:00.0/class", "0x030200\n"),
                ("sys/bus/pci/devices/0000:01:00.0/vendor", "0x10de\n"),
                ("sys/bus/pci/devices/0000:01:00.0/power/runtime_status", "suspended\n"),
                ("sys/bus/pci/devices/0000:01:00.0/hwmon/hwmon3/temp1_input", "41000\n"),
            ],
        );
        // the NVIDIA driver is bound to the card (a symlink to the driver, as sysfs has it)
        let drv = fs.path("sys/bus/pci/drivers/nvidia");
        std::fs::create_dir_all(&drv).unwrap();
        std::os::unix::fs::symlink(&drv, fs.path("sys/bus/pci/devices/0000:01:00.0/driver")).unwrap();
        let g = scan(&fs);
        assert_eq!(g.len(), 2);
        let dgpu = g.iter().find(|x| x.vendor == "nvidia").unwrap();
        assert_eq!(dgpu.awake, Some(false));
        assert!(nvidia(dgpu, 1).is_empty(), "no nvidia-smi call while the card sleeps");
        let v = collect(&fs, 1);
        assert_eq!(v.iter().find(|m| m.id == "gpu.0000_01_00_0.awake").unwrap().value, Some(0.0));
        assert!(v.iter().all(|m| m.id != "gpu.0000_01_00_0.temp"), "a sleeping card's thermometer is not read either");
        assert!(v.iter().find(|m| m.id == "gpu.dedicated").unwrap().shown().contains("asleep"));
    }

    #[test]
    fn amd_cards_give_load_and_video_memory_and_a_machine_with_no_card_says_so() {
        let fs = tree(
            "gpu3",
            &[
                ("sys/bus/pci/devices/0000:03:00.0/class", "0x030000\n"),
                ("sys/bus/pci/devices/0000:03:00.0/vendor", "0x1002\n"),
                ("sys/bus/pci/devices/0000:03:00.0/gpu_busy_percent", "37\n"),
                ("sys/bus/pci/devices/0000:03:00.0/mem_info_vram_used", "1073741824\n"),
                ("sys/bus/pci/devices/0000:03:00.0/mem_info_vram_total", "8589934592\n"),
            ],
        );
        let v = collect(&fs, 1);
        assert_eq!(v.iter().find(|m| m.id.ends_with(".busy_pct")).unwrap().value, Some(37.0));
        assert_eq!(v.iter().find(|m| m.id.ends_with(".vram_total")).unwrap().value, Some(8_589_934_592.0));
        let none = collect(&tree("gpu4", &[]), 1);
        assert!(none.iter().find(|m| m.id == "gpu.dedicated").unwrap().shown().contains("no dedicated"));
    }

    #[test]
    fn intel_busy_is_estimated_from_idle_residency_and_labelled_as_an_estimate() {
        assert!((busy_from_rc6((1000, 10_000), (1900, 11_000)).unwrap() - 10.0).abs() < 1e-6, "idle 900 of 1000 ms: 10 % busy");
        assert_eq!(busy_from_rc6((1000, 10_000), (1000, 11_000)), Some(100.0));
        assert_eq!(busy_from_rc6((1000, 10_000), (1000, 10_100)), None, "too short an interval says nothing");
        assert_eq!(busy_from_rc6((5000, 10_000), (4000, 11_000)), None, "a counter that went backwards (a reset) says nothing");
        let fs = tree("gpu6", &[("sys/bus/pci/devices/0000:00:02.0/class", "0x030000\n"), ("sys/bus/pci/devices/0000:00:02.0/vendor", "0x8086\n"), ("sys/bus/pci/devices/0000:00:02.0/power/runtime_status", "active\n"), ("sys/bus/pci/devices/0000:00:02.0/drm/card1/gt/gt0/rc6_residency_ms", "1000\n"), ("sys/bus/pci/devices/0000:00:02.0/drm/card1/gt/gt0/rps_act_freq_mhz", "450\n")]);
        let mut prev = Prev::new();
        let first = collect_with(&fs, 10_000, &mut prev);
        assert!(first.iter().all(|m| !m.id.ends_with("busy_pct")), "the first pass has nothing to difference against: no reading, not a zero");
        std::fs::write(fs.path("sys/bus/pci/devices/0000:00:02.0/drm/card1/gt/gt0/rc6_residency_ms"), "1800\n").unwrap();
        let second = collect_with(&fs, 11_000, &mut prev);
        let b = second.iter().find(|m| m.id.ends_with("busy_pct")).unwrap();
        assert!((b.value.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(b.kind, crate::metric::Kind::Estimated);
        assert_eq!(second.iter().find(|m| m.id.ends_with("freq_act_mhz")).unwrap().value, Some(450.0));
    }

    #[test]
    fn integrated_and_dedicated_are_told_apart_and_named() {
        let fs = tree(
            "gpu5",
            &[
                ("sys/bus/pci/devices/0000:00:02.0/class", "0x030000\n"),
                ("sys/bus/pci/devices/0000:00:02.0/vendor", "0x8086\n"),
                ("sys/bus/pci/devices/0000:00:02.0/device", "0xa7a0\n"),
                ("sys/bus/pci/devices/0000:00:02.0/boot_vga", "1\n"),
                ("sys/bus/pci/devices/0000:01:00.0/class", "0x030200\n"),
                ("sys/bus/pci/devices/0000:01:00.0/vendor", "0x10de\n"),
                ("sys/bus/pci/devices/0000:01:00.0/device", "0x28e0\n"),
            ],
        );
        let ids = "8086  Intel Corporation\n\ta7a0  Raptor Lake-P [Iris Xe Graphics]\n10de  NVIDIA Corporation\n\t28e0  AD107M [GeForce RTX 4060 Max-Q / Mobile]\n";
        let d = describe(&fs, ids);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].kind, d[0].name.as_str()), (Kind::Integrated, "Raptor Lake-P [Iris Xe Graphics]"));
        assert_eq!(d[1].kind, Kind::Dedicated);
        assert!(d[1].name.contains("RTX 4060"));
        // an AMD chip alone is the processor's graphics; beside another one that did not boot it, it is a card
        let g = |boot: bool| Gpu { pci: "x".into(), vendor: "amd", driver: None, awake: None, boot_vga: boot };
        assert_eq!(kind_of(&g(true), &[g(true)]), Kind::Integrated);
        assert_eq!(kind_of(&g(false), &[g(false), Gpu { vendor: "intel", ..g(true) }]), Kind::Dedicated);
    }

    #[test]
    fn nvidia_smi_csv_is_parsed_with_and_without_the_power_column() {
        assert_eq!(parse_nvidia("12, 1024, 8188, 47, 23.50\n"), Some((12.0, 1024.0, 8188.0, 47.0, Some(23.5))));
        assert_eq!(parse_nvidia("12, 1024, 8188, 47\n"), Some((12.0, 1024.0, 8188.0, 47.0, None)));
        assert_eq!(parse_nvidia("12, [N/A], 8188, 47\n"), None, "a column that is not a number: no reading rather than a made-up one");
        assert_eq!(parse_nvidia(""), None);
    }
}
