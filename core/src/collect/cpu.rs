//! CPU: frequency (now, cap, hardware maximum), governor, turbo, throttling, load, package power. Sources: cpufreq, `thermal_throttle`, `/proc/loadavg`,
//! Intel RAPL. Throttle counters and RAPL are Intel's: on another CPU they are `unavailable` (said, not hidden); RAPL is usually readable by root only,
//! which is a `denied` state with the one-line fix, not an empty field.

use crate::metric::{from_state, Fs, Metric, State, Unit};

/// what the next call needs from this one (the RAPL energy counter and when it was read)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub rapl_uj: Option<u64>,
    pub at_ms: u64,
}

fn cpus(fs: &Fs) -> Vec<String> {
    fs.list("sys/devices/system/cpu").into_iter().filter(|n| n.strip_prefix("cpu").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()))).collect()
}

/// the power of the package from two readings of the energy counter (microjoules), with the counter's wrap-around; None when time did not pass
pub fn watts(prev_uj: u64, now_uj: u64, wrap_uj: u64, dt_ms: u64) -> Option<f64> {
    if dt_ms == 0 {
        return None;
    }
    let d = if now_uj >= prev_uj { now_uj - prev_uj } else { wrap_uj.saturating_sub(prev_uj) + now_uj };
    Some(d as f64 / 1e6 / (dt_ms as f64 / 1000.0))
}

pub fn collect(fs: &Fs, prev: Option<&Raw>, at: u64) -> (Vec<Metric>, Raw) {
    let mut v = vec![];
    let list = cpus(fs);
    let f = |c: &str, name: &str| format!("sys/devices/system/cpu/{c}/cpufreq/{name}");
    // frequency
    let cur: Vec<f64> = list.iter().filter_map(|c| fs.num(&f(c, "scaling_cur_freq")).ok()).map(|k| k / 1000.0).collect();
    if cur.is_empty() {
        v.push(Metric::gone("cpu.freq.mhz", "CPU frequency", Unit::Megahertz, "cpufreq", "this machine does not report CPU frequency (no cpufreq)", at));
    } else {
        v.push(Metric::ok("cpu.freq.mhz", "CPU frequency (average of the cores)", cur.iter().sum::<f64>() / cur.len() as f64, Unit::Megahertz, "cpufreq/scaling_cur_freq", at));
        v.push(Metric::ok("cpu.freq.fastest_mhz", "Fastest core now", cur.iter().cloned().fold(0.0, f64::max), Unit::Megahertz, "cpufreq/scaling_cur_freq", at));
    }
    if let Some(c) = list.first() {
        if let Ok(k) = fs.num(&f(c, "scaling_max_freq")) {
            v.push(Metric::ok("cpu.freq.cap_mhz", "Speed limit set by the system", k / 1000.0, Unit::Megahertz, "cpufreq/scaling_max_freq", at));
        }
        if let Ok(k) = fs.num(&f(c, "cpuinfo_max_freq")) {
            v.push(Metric::ok("cpu.freq.hw_max_mhz", "Highest speed the chip can reach", k / 1000.0, Unit::Megahertz, "cpufreq/cpuinfo_max_freq", at));
        }
        match fs.read(&f(c, "scaling_governor")) {
            Ok(g) => v.push(Metric::word("cpu.governor", "Governor", g, "cpufreq/scaling_governor", at)),
            Err(st) => v.push(from_state("cpu.governor", "Governor", Unit::Text, "cpufreq/scaling_governor", st, at)),
        }
    }
    // turbo (Intel pstate: no_turbo = 1 means switched off)
    match fs.num("sys/devices/system/cpu/intel_pstate/no_turbo") {
        Ok(n) => v.push(Metric::ok("cpu.turbo", "Turbo boost allowed", if n == 0.0 { 1.0 } else { 0.0 }, Unit::Flag, "intel_pstate/no_turbo", at)),
        Err(st) => v.push(from_state("cpu.turbo", "Turbo boost allowed", Unit::Flag, "intel_pstate/no_turbo", st, at)),
    }
    // throttling: how many times the cores and the package were slowed by heat (Intel counters, since boot)
    let counts: Vec<f64> = list.iter().filter_map(|c| fs.num(&format!("sys/devices/system/cpu/{c}/thermal_throttle/core_throttle_count")).ok()).collect();
    let pkg = list.first().and_then(|c| fs.num(&format!("sys/devices/system/cpu/{c}/thermal_throttle/package_throttle_count")).ok());
    if counts.is_empty() && pkg.is_none() {
        v.push(Metric::gone("cpu.throttle.count", "Times the CPU slowed itself because of heat", Unit::Count, "thermal_throttle", "this CPU does not report it (the counters are Intel's)", at));
    } else {
        v.push(Metric::ok("cpu.throttle.count", "Times the CPU slowed itself because of heat (since boot)", counts.iter().sum::<f64>() + pkg.unwrap_or(0.0), Unit::Count, "thermal_throttle/*_throttle_count", at));
    }
    // load
    match fs.read("proc/loadavg") {
        Ok(t) => {
            let n: Vec<f64> = t.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
            if n.len() == 3 {
                for (i, name) in ["1 minute", "5 minutes", "15 minutes"].iter().enumerate() {
                    v.push(Metric::ok(format!("cpu.load{}", [1, 5, 15][i]), format!("Load, {name}"), n[i], Unit::Count, "proc/loadavg", at));
                }
            }
        }
        Err(st) => v.push(from_state("cpu.load1", "Load", Unit::Count, "proc/loadavg", st, at)),
    }
    // package power from the RAPL counter
    let rapl = "sys/class/powercap/intel-rapl:0/energy_uj";
    let mut raw = Raw { rapl_uj: None, at_ms: at };
    match fs.num(rapl) {
        Ok(uj) => {
            raw.rapl_uj = Some(uj as u64);
            let wrap = fs.num("sys/class/powercap/intel-rapl:0/max_energy_range_uj").unwrap_or(f64::MAX) as u64;
            match prev.and_then(|p| p.rapl_uj.map(|u| watts(u, uj as u64, wrap, at.saturating_sub(p.at_ms)))).flatten() {
                Some(w) => v.push(Metric::ok("cpu.power.pkg_w", "CPU package power", w, Unit::Watt, "intel-rapl energy_uj", at)),
                None => v.push(Metric::gone("cpu.power.pkg_w", "CPU package power", Unit::Watt, "intel-rapl energy_uj", "needs two readings: wait one interval", at)),
            }
        }
        Err(State::Denied { .. }) => v.push(Metric::denied("cpu.power.pkg_w", "CPU package power", Unit::Watt, "intel-rapl energy_uj", "the energy counter is readable by root only", "sudo chmod a+r /sys/class/powercap/intel-rapl:0/energy_uj (lasts until the next boot)", at)),
        Err(st) => v.push(from_state("cpu.power.pkg_w", "CPU package power", Unit::Watt, "intel-rapl energy_uj", st, at)),
    }
    (v, raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    fn files(extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
        let mut v = vec![
            ("sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq", "1700000\n"),
            ("sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq", "3100000\n"),
            ("sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq", "4900000\n"),
            ("sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq", "4900000\n"),
            ("sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", "powersave\n"),
            ("sys/devices/system/cpu/intel_pstate/no_turbo", "0\n"),
            ("sys/devices/system/cpu/cpu0/thermal_throttle/core_throttle_count", "3\n"),
            ("sys/devices/system/cpu/cpu1/thermal_throttle/core_throttle_count", "2\n"),
            ("sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_count", "7\n"),
            ("proc/loadavg", "4.57 4.99 3.53 3/1862 12345\n"),
        ];
        v.extend_from_slice(extra);
        v
    }
    fn get<'a>(v: &'a [Metric], id: &str) -> &'a Metric {
        v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("no {id} in {:?}", v.iter().map(|m| &m.id).collect::<Vec<_>>()))
    }

    #[test]
    fn a_machine_with_cpufreq_and_intel_counters_reads_fully() {
        let fs = tree("cpu1", &files(&[]));
        let (v, _) = collect(&fs, None, 1000);
        assert_eq!(get(&v, "cpu.freq.mhz").value, Some(2400.0), "the average of 1700 and 3100");
        assert_eq!(get(&v, "cpu.freq.fastest_mhz").value, Some(3100.0));
        assert_eq!(get(&v, "cpu.freq.cap_mhz").value, Some(4900.0));
        assert_eq!(get(&v, "cpu.governor").text.as_deref(), Some("powersave"));
        assert_eq!(get(&v, "cpu.turbo").value, Some(1.0));
        assert_eq!(get(&v, "cpu.throttle.count").value, Some(12.0), "core counts plus the package count");
        assert_eq!(get(&v, "cpu.load5").value, Some(4.99));
    }

    #[test]
    fn what_the_machine_lacks_is_said_per_reading_and_never_a_zero() {
        // a machine with nothing: every reading is unavailable with its reason
        let fs = tree("cpu2", &[("proc/loadavg", "0.10 0.10 0.10 1/1 1\n")]);
        let (v, _) = collect(&fs, None, 1);
        for id in ["cpu.freq.mhz", "cpu.throttle.count", "cpu.turbo", "cpu.power.pkg_w"] {
            let m = get(&v, id);
            assert_eq!(m.value, None, "{id} has no value");
            assert!(!m.is_ok(), "{id} is not ok");
        }
        assert!(get(&v, "cpu.throttle.count").shown().contains("Intel"), "{}", get(&v, "cpu.throttle.count").shown());
        assert_eq!(get(&v, "cpu.load1").value, Some(0.10));
    }

    #[test]
    fn a_turbo_that_is_switched_off_reads_as_no() {
        let fs = tree("cpu3", &files(&[("sys/devices/system/cpu/intel_pstate/no_turbo", "1\n")]));
        assert_eq!(get(&collect(&fs, None, 1).0, "cpu.turbo").value, Some(0.0));
    }

    #[test]
    fn package_power_comes_from_two_readings_with_the_wraparound() {
        assert_eq!(watts(1_000_000, 11_000_000, u64::MAX, 2000), Some(5.0), "10 J in 2 s");
        assert_eq!(watts(9_000_000, 1_000_000, 10_000_000, 1000), Some(2.0), "wrapped: 1 J to the top plus 1 J");
        assert_eq!(watts(5, 5, 100, 0), None, "no time passed");
        let a = tree("cpu4", &files(&[("sys/class/powercap/intel-rapl:0/energy_uj", "1000000\n")]));
        let (m1, raw) = collect(&a, None, 1000);
        assert!(get(&m1, "cpu.power.pkg_w").value.is_none(), "the first reading has nothing to compare with");
        assert_eq!(raw.rapl_uj, Some(1_000_000));
        let b = tree("cpu5", &files(&[("sys/class/powercap/intel-rapl:0/energy_uj", "6000000\n")]));
        let (m2, _) = collect(&b, Some(&raw), 2000);
        assert_eq!(get(&m2, "cpu.power.pkg_w").value, Some(5.0), "5 J in 1 s");
    }

    #[test]
    fn a_root_only_energy_counter_is_a_denied_with_the_fix() {
        use std::os::unix::fs::PermissionsExt;
        let a = tree("cpu6", &files(&[("sys/class/powercap/intel-rapl:0/energy_uj", "1\n")]));
        let p = a.path("sys/class/powercap/intel-rapl:0/energy_uj");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_to_string(&p).is_err() {
            let (v, _) = collect(&a, None, 1);
            let m = get(&v, "cpu.power.pkg_w");
            assert!(matches!(&m.state, State::Denied { fix, .. } if fix.contains("chmod")), "{:?}", m.state);
        }
    }
}
