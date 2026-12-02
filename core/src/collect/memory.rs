//! Memory: what is used and available, swap, **pressure** (PSI: how long the system waited for memory), zram, and the reclaim counters. Pressure is the
//! number that says "the computer is short of memory" better than "used": a machine can use 90 % and wait for nothing.

use crate::metric::{from_state, Fs, Metric, Unit};

/// `/proc/meminfo` as (name, kB)
pub fn parse_meminfo(t: &str) -> Vec<(String, f64)> {
    t.lines().filter_map(|l| {
        let (k, r) = l.split_once(':')?;
        Some((k.trim().to_string(), r.split_whitespace().next()?.parse::<f64>().ok()?))
    }).collect()
}

/// one line of `/proc/pressure/memory`: ("some" | "full", avg10, avg60, avg300, total µs)
pub fn parse_psi(t: &str) -> Vec<(String, f64, f64, f64, f64)> {
    t.lines().filter_map(|l| {
        let mut it = l.split_whitespace();
        let kind = it.next()?.to_string();
        let mut get = |k: &str| it.clone().find_map(|x| x.strip_prefix(k)).and_then(|x| x.parse::<f64>().ok());
        Some((kind, get("avg10=")?, get("avg60=")?, get("avg300=")?, get("total=")?))
    }).collect()
}

/// pages swapped in and out since boot, from /proc/vmstat (pswpin, pswpout)
pub fn parse_vmstat_swap(t: &str) -> Option<(u64, u64)> {
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.trim().parse::<u64>().ok()));
    Some((get("pswpin ")?, get("pswpout ")?))
}

/// what a pressure level means for a person (some, 10-second average, percent of time spent waiting)
pub fn pressure_words(some_avg10: f64) -> &'static str {
    if some_avg10 < 1.0 {
        "no waiting: memory is not a problem"
    } else if some_avg10 < 10.0 {
        "now and then something waits for memory"
    } else if some_avg10 < 30.0 {
        "programs often wait for memory: it feels slow at times"
    } else {
        "the system spends a large part of its time waiting for memory: it feels stuck"
    }
}

pub fn collect(fs: &Fs, at: u64) -> Vec<Metric> {
    let mut v = vec![];
    match fs.read("proc/meminfo") {
        Ok(t) => {
            let m = parse_meminfo(&t);
            let g = |k: &str| m.iter().find(|x| x.0 == k).map(|x| x.1 * 1024.0);
            let (total, avail) = (g("MemTotal"), g("MemAvailable"));
            if let (Some(t), Some(a)) = (total, avail) {
                v.push(Metric::ok("mem.total", "Memory", t, Unit::Bytes, "proc/meminfo MemTotal", at));
                v.push(Metric::ok("mem.available", "Available without swapping", a, Unit::Bytes, "proc/meminfo MemAvailable", at));
                v.push(Metric::ok("mem.used_pct", "Memory in use", 100.0 * (t - a) / t, Unit::Percent, "proc/meminfo", at));
            }
            for (id, label, key) in [("mem.cached", "File cache", "Cached"), ("mem.free", "Completely empty", "MemFree"), ("mem.buffers", "Buffers", "Buffers"), ("mem.dirty", "Waiting to be written to disk", "Dirty"), ("swap.total", "Swap", "SwapTotal")] {
                if let Some(x) = g(key) {
                    v.push(Metric::ok(id, label, x, Unit::Bytes, format!("proc/meminfo {key}"), at));
                }
            }
            if let (Some(t), Some(f)) = (g("SwapTotal"), g("SwapFree")) {
                v.push(Metric::ok("swap.used", "Swap in use", t - f, Unit::Bytes, "proc/meminfo", at));
                if t > 0.0 {
                    v.push(Metric::ok("swap.used_pct", "Swap in use", 100.0 * (t - f) / t, Unit::Percent, "proc/meminfo", at));
                }
            }
        }
        Err(st) => v.push(from_state("mem.total", "Memory", Unit::Bytes, "proc/meminfo", st, at)),
    }
    match fs.read("proc/pressure/memory") {
        Ok(t) => {
            for (kind, a10, a60, a300, _total) in parse_psi(&t) {
                for (w, x) in [("10", a10), ("60", a60), ("300", a300)] {
                    v.push(Metric::ok(format!("mem.psi.{kind}.avg{w}"), format!("Waiting for memory ({kind}), {w}-second average"), x, Unit::Percent, "proc/pressure/memory", at));
                }
            }
        }
        Err(_) => v.push(Metric::gone("mem.psi.some.avg10", "Waiting for memory", Unit::Percent, "proc/pressure/memory", "this kernel has no pressure information (PSI)", at)),
    }
    // zram: compressed swap in memory
    let zr = fs.list("sys/block").into_iter().find(|n| n.starts_with("zram"));
    if let Some(z) = zr {
        let orig = fs.num(&format!("sys/block/{z}/mm_stat")).ok();
        // mm_stat: orig_data_size compr_data_size mem_used_total …
        if let (Some(o), Ok(t)) = (orig, fs.read(&format!("sys/block/{z}/mm_stat"))) {
            let f: Vec<f64> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if f.len() >= 2 && f[1] > 0.0 {
                v.push(Metric::ok("zram.ratio", "Compression of the swap in memory", o / f[1], Unit::Count, format!("sys/block/{z}/mm_stat"), at));
            }
            v.push(Metric::ok("zram.stored", "Stored in compressed swap", o, Unit::Bytes, format!("sys/block/{z}/mm_stat"), at));
        }
    }
    // reclaim counters since boot
    if let Ok(t) = fs.read("proc/vmstat") {
        let m: std::collections::HashMap<&str, f64> = t.lines().filter_map(|l| { let (k, x) = l.split_once(' ')?; Some((k, x.trim().parse().ok()?)) }).collect();
        for (id, label, keys) in [("vm.oom_kill", "Programs killed for lack of memory (since boot)", &["oom_kill"][..]), ("vm.pswpin", "Pages read back from swap (since boot)", &["pswpin"][..]), ("vm.pswpout", "Pages written to swap (since boot)", &["pswpout"][..]), ("vm.pgscan", "Pages scanned to free memory (since boot)", &["pgscan_kswapd", "pgscan_direct"][..])] {
            let s: Vec<f64> = keys.iter().filter_map(|k| m.get(k).copied()).collect();
            if !s.is_empty() {
                v.push(Metric::ok(id, label, s.iter().sum(), Unit::Count, "proc/vmstat", at));
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn swap_counters_come_from_vmstat() {
        let t = "nr_free_pages 10\npswpin 120\npswpout 4500\npgfault 5\n";
        assert_eq!(super::parse_vmstat_swap(t), Some((120, 4500)));
        assert_eq!(super::parse_vmstat_swap("nothing here"), None);
    }

    use super::*;
    use crate::collect::tree;

    const MEMINFO: &str = "MemTotal:       16000000 kB\nMemFree:          400000 kB\nMemAvailable:    9000000 kB\nCached:          5000000 kB\nDirty:               120 kB\nSwapTotal:       8000000 kB\nSwapFree:        6600000 kB\n";

    #[test]
    fn meminfo_and_pressure_give_used_available_swap_and_waiting() {
        let fs = tree("mem1", &[("proc/meminfo", MEMINFO), ("proc/pressure/memory", "some avg10=2.50 avg60=1.00 avg300=0.40 total=9196175\nfull avg10=0.30 avg60=0.10 avg300=0.00 total=8947318\n")]);
        let v = collect(&fs, 1);
        let g = |id: &str| v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}")).value;
        assert_eq!(g("mem.total"), Some(16_000_000.0 * 1024.0));
        assert!((g("mem.used_pct").unwrap() - 43.75).abs() < 0.01, "(16000000 - 9000000) / 16000000");
        assert_eq!(g("swap.used"), Some(1_400_000.0 * 1024.0));
        assert!((g("swap.used_pct").unwrap() - 17.5).abs() < 0.01);
        assert_eq!(g("mem.psi.some.avg10"), Some(2.5));
        assert_eq!(g("mem.psi.full.avg300"), Some(0.0));
    }

    #[test]
    fn a_kernel_without_pressure_information_says_so_instead_of_showing_no_waiting() {
        let fs = tree("mem2", &[("proc/meminfo", MEMINFO)]);
        let m = collect(&fs, 1).into_iter().find(|m| m.id == "mem.psi.some.avg10").unwrap();
        assert_eq!(m.value, None, "no PSI is not 0 % waiting");
        assert!(m.shown().contains("PSI"));
    }

    #[test]
    fn garbage_in_meminfo_gives_what_can_be_given_and_no_crash() {
        assert!(parse_meminfo("nonsense\n:\nX: y kB\n").is_empty());
        let fs = tree("mem3", &[("proc/meminfo", "MemTotal: lots kB\nSwapTotal: 100 kB\nSwapFree: 40 kB\n")]);
        let v = collect(&fs, 1);
        assert!(v.iter().all(|m| m.id != "mem.total"), "no total, no percentage computed from nothing");
        assert!(v.iter().any(|m| m.id == "swap.used"));
        assert!(parse_psi("garbage").is_empty());
    }

    #[test]
    fn the_words_for_pressure_get_stronger_with_the_number() {
        assert!(pressure_words(0.0).contains("not a problem"));
        assert!(pressure_words(5.0).contains("now and then"));
        assert!(pressure_words(20.0).contains("often"));
        assert!(pressure_words(60.0).contains("stuck"));
    }

    #[test]
    fn zram_and_reclaim_counters_are_read_when_there_are_any() {
        let fs = tree("mem4", &[("proc/meminfo", MEMINFO), ("sys/block/zram0/mm_stat", "4000000 1000000 1200000 0 0 0 0 0\n"), ("proc/vmstat", "oom_kill 2\npswpin 10\npswpout 30\npgscan_kswapd 100\npgscan_direct 50\n")]);
        let v = collect(&fs, 1);
        let g = |id: &str| v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}")).value;
        assert_eq!(g("zram.ratio"), Some(4.0));
        assert_eq!(g("vm.oom_kill"), Some(2.0));
        assert_eq!(g("vm.pgscan"), Some(150.0));
    }
}
