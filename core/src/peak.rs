//! "What was happening then": the highest point of a recorded reading in a span, and which programs were the busiest at that moment (from the per-program readings the
//! recorder writes once a minute). It connects a spike on a chart to the programs that were there, without guessing: when nothing was recorded for that moment it says so.

use crate::store::Store;

#[derive(Clone, Debug, PartialEq)]
pub struct Peak {
    pub at_ms: i64,
    pub value: f64,
    /// the busiest programs by processor at that time (name, percent of one core) and by memory (name, bytes); empty when the recorder had not written them
    pub by_cpu: Vec<(String, f64)>,
    pub by_mem: Vec<(String, f64)>,
}

/// the highest value of a series within `half` ms of `at` (a program that spiked for a minute must not be averaged away by the quiet minutes around it)
fn around(store: &Store, id: &str, at: i64, half: i64) -> Option<f64> {
    let pts = store.series(id, at - half, at + half, 1).ok()?;
    pts.first().map(|p| p.max)
}

pub fn find(store: &Store, id: &str, from_ms: i64, to_ms: i64) -> Option<Peak> {
    let pts = store.series(id, from_ms, to_ms, 600).ok()?;
    let top = pts.iter().max_by(|a, b| a.max.partial_cmp(&b.max).unwrap_or(std::cmp::Ordering::Equal))?;
    let (at, value) = (top.at_ms, top.max);
    let ids = store.ids().ok()?;
    let mut by_cpu = vec![];
    let mut by_mem = vec![];
    // the programs' readings are one a minute: look two minutes either side of the peak
    for pid in ids.iter().filter(|i| i.starts_with("proc.cpu.") || i.starts_with("proc.mem.")) {
        if let Some(v) = around(store, pid, at, 120_000) {
            let name = pid.trim_start_matches("proc.cpu.").trim_start_matches("proc.mem.").to_string();
            if pid.starts_with("proc.cpu.") {
                by_cpu.push((name, v));
            } else {
                by_mem.push((name, v));
            }
        }
    }
    by_cpu.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    by_mem.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    by_cpu.truncate(3);
    by_mem.truncate(3);
    Some(Peak { at_ms: at, value, by_cpu, by_mem })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metric::{Metric, Unit};

    #[test]
    fn the_peak_is_found_and_the_programs_that_were_busy_then_are_named() {
        let mut s = Store::in_memory();
        let base = 10_000_000u64;
        let mut v = vec![];
        for k in 0..30u64 {
            let at = base + k * 60_000;
            let load = if k == 20 { 12.0 } else { 1.0 };
            v.push(Metric::ok("cpu.load1", "l", load, Unit::Count, "t", at));
            v.push(Metric::ok("proc.cpu.firefox", "f", if k == 20 { 380.0 } else { 20.0 }, Unit::Percent, "t", at));
            v.push(Metric::ok("proc.cpu.steady", "s", 15.0, Unit::Percent, "t", at));
            v.push(Metric::ok("proc.mem.firefox", "f", 2.0e9, Unit::Bytes, "t", at));
        }
        s.append(&v).unwrap();
        let p = find(&s, "cpu.load1", base as i64, (base + 40 * 60_000) as i64).unwrap();
        assert_eq!(p.at_ms, (base + 20 * 60_000) as i64);
        assert_eq!(p.value, 12.0);
        assert_eq!(p.by_cpu[0].0, "firefox", "{:?}", p.by_cpu);
        assert!(p.by_cpu[0].1 > 100.0);
        assert_eq!(p.by_mem[0].0, "firefox");
    }

    #[test]
    fn a_span_with_no_readings_has_no_peak_and_one_without_programs_names_none() {
        let mut s = Store::in_memory();
        assert!(find(&s, "cpu.load1", 0, 1_000_000).is_none());
        s.append(&[Metric::ok("cpu.load1", "l", 3.0, Unit::Count, "t", 500)]).unwrap();
        let p = find(&s, "cpu.load1", 0, 1_000_000).unwrap();
        assert!(p.by_cpu.is_empty() && p.by_mem.is_empty(), "nothing recorded about programs: none named, none invented");
    }
}
