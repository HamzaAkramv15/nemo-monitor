//! Timeline: one reading over a span of time, and under it the events of that span (crashes, failures, heat, the desktop's findings appearing and clearing),
//! so "the computer felt slow at 14:32" can be set next to "memory waiting went up at 14:31" and "the shell restarted at 14:30". Built from the stored history only.

use std::collections::VecDeque;

use eframe::egui::{RichText, Ui};
use nemo_monitor_core::metric::{fmt, now_ms, Unit};
use nemo_monitor_core::store::Point;

use super::Env;
use crate::i18n::tr;
use crate::theme::*;
use crate::widgets::*;

const RANGES: [(&str, i64); 5] = [("1 hour", 3_600_000), ("6 hours", 6 * 3_600_000), ("24 hours", 24 * 3_600_000), ("7 days", 7 * 86_400_000), ("30 days", 30 * 86_400_000)];

#[derive(Default)]
pub struct TimelineState {
    range: usize,
    metric: usize,
}

/// (id, label, unit) of what can be charted, for the readings this computer has
/// the older samples file (one reading a minute) as chart points, for the readings it has: the same things the recorded history charts, plus what only it has
pub fn legacy_points(samples: &[nemo_monitor_core::history::Sample], id: &str) -> Vec<Point> {
    let f: fn(&nemo_monitor_core::history::Sample) -> Option<f32> = match id {
        "cpu.load1" => |s| Some(s.load1),
        "mem.used_pct" => |s| Some(s.mem),
        "mem.psi.some.avg10" => |s| if s.psi >= 0.0 { Some(s.psi) } else { None },
        "legacy.cpu" => |s| Some(s.cpu),
        "legacy.disk_r" => |s| Some(s.disk_r),
        "legacy.disk_w" => |s| Some(s.disk_w),
        "legacy.net_rx" => |s| Some(s.net_rx),
        "legacy.net_tx" => |s| Some(s.net_tx),
        _ => return vec![],
    };
    samples.iter().filter_map(|s| f(s).map(|v| Point { at_ms: s.ts as i64 * 1000, avg: v as f64, min: v as f64, max: v as f64 })).collect()
}

/// recorded readings, with the older samples filling the time before the first recorded one
pub fn merged(store_pts: Vec<Point>, legacy: Vec<Point>, from: i64, to: i64) -> (Vec<Point>, usize, usize) {
    let first = store_pts.first().map(|p| p.at_ms).unwrap_or(i64::MAX);
    let old: Vec<Point> = legacy.into_iter().filter(|p| p.at_ms >= from && p.at_ms <= to && p.at_ms < first).collect();
    let (n_store, n_old) = (store_pts.len(), old.len());
    let mut all = old;
    all.extend(store_pts);
    (all, n_store, n_old)
}

pub fn choices(env: &Env, samples: &[nemo_monitor_core::history::Sample]) -> Vec<(String, String, Unit)> {
    let mut v: Vec<(String, String, Unit)> = vec![];
    let has = |id: &str| env.latest.iter().any(|m| m.id == id && m.is_ok());
    for (id, label, unit) in [("cpu.load1", "Load", Unit::Count), ("mem.used_pct", "Memory in use", Unit::Percent), ("mem.psi.some.avg10", "Waiting for memory", Unit::Percent), ("swap.used_pct", "Swap in use", Unit::Percent), ("cpu.freq.mhz", "Processor speed", Unit::Megahertz), ("bat.power_w", "Power drawn", Unit::Watt), ("bat.percent", "Battery charge", Unit::Percent)] {
        if has(id) {
            v.push((id.into(), label.into(), unit));
        }
    }
    if let Some(m) = nemo_monitor_core::collect::sensors::cpu_package(&env.latest) {
        v.push((m.id.clone(), "Processor temperature".into(), Unit::Celsius));
    }
    for m in env.latest.iter().filter(|m| m.is_ok() && m.id.starts_with("disk.") && m.id.ends_with(".util_pct")) {
        v.push((m.id.clone(), "Disk busy".into(), Unit::Percent));
        break;
    }
    for m in env.latest.iter().filter(|m| m.is_ok() && m.id.starts_with("disk.") && m.id.ends_with("write_lat_ms")) {
        v.push((m.id.clone(), "Disk write wait".into(), Unit::Millis));
        break;
    }
    // what the older samples file has and the recorded history does not (it is the same computer's history, so it is offered the same way)
    if !samples.is_empty() {
        for (id, label, unit) in [("legacy.cpu", "Processor use", Unit::Percent), ("legacy.disk_r", "Disk reading", Unit::BytesPerSec), ("legacy.disk_w", "Disk writing", Unit::BytesPerSec), ("legacy.net_rx", "Network download", Unit::BytesPerSec), ("legacy.net_tx", "Network upload", Unit::BytesPerSec)] {
            v.push((id.into(), label.into(), unit));
        }
    }
    v
}

/// equal steps over [from, to]: each the average of the points in it; a step with none repeats the one before (the chart needs a value at every step)
pub fn resample(p: &[Point], from: i64, to: i64, n: usize) -> VecDeque<f32> {
    let mut out = VecDeque::with_capacity(n);
    if n == 0 || to <= from {
        return out;
    }
    let step = (to - from) as f64 / n as f64;
    let mut sums = vec![(0.0f64, 0u32); n];
    for pt in p.iter().filter(|x| x.at_ms >= from && x.at_ms <= to) {
        let i = (((pt.at_ms - from) as f64 / step) as usize).min(n - 1);
        sums[i].0 += pt.avg;
        sums[i].1 += 1;
    }
    let mut last: Option<f32> = None;
    for (s, c) in sums {
        let v = if c > 0 { Some((s / c as f64) as f32) } else { last };
        if let Some(v) = v {
            last = Some(v);
            out.push_back(v);
        } else {
            // before the first reading: nothing to show yet
            out.push_back(f32::NAN);
        }
    }
    // the chart cannot draw a gap: trim the leading steps with no data
    while out.front().is_some_and(|v| v.is_nan()) {
        out.pop_front();
    }
    out
}

fn when(ms: i64) -> String {
    let tm = nemo_px::time::local_tm(ms / 1000);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.year, tm.mon, tm.day, tm.hour, tm.min)
}

pub fn show(ui: &mut Ui, env: &Env, samples: &[nemo_monitor_core::history::Sample], st: &mut TimelineState, level: crate::level::Level) {
    use crate::level::Level;
    let Some(store) = env.store.clone() else { return dim(ui, "Starting…") };
    let mut ch = choices(env, samples);
    if level == Level::Beginner {
        // one chart a person understands: how busy the computer was, and how full memory was
        ch.retain(|c| c.0 == "cpu.load1" || c.0 == "mem.used_pct");
        for c in ch.iter_mut() {
            c.1 = if c.0 == "cpu.load1" { "How busy".into() } else { "How full memory was".into() };
        }
    }
    if ch.is_empty() {
        return dim(ui, "No readings yet.");
    }
    st.metric = st.metric.min(ch.len() - 1);
    if level == Level::Beginner {
        st.range = st.range.min(2);
    }
    let shown: Vec<&str> = RANGES.iter().take(if level == Level::Beginner { 3 } else { RANGES.len() }).map(|r| r.0).collect();
    if let Some(i) = chips(ui, &shown, st.range, c_accent()) {
        st.range = i;
    }
    ui.add_space(S1);
    if let Some(i) = chips(ui, &ch.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), st.metric, c_accent()) {
        st.metric = i;
    }
    ui.add_space(S2);
    let (id, label, unit) = ch[st.metric].clone();
    let now = now_ms() as i64;
    let span = RANGES[st.range].1;
    let (store_pts, events) = match store.lock() {
        Ok(g) => (g.series(&id, now - span, now, 400).unwrap_or_default(), g.events(now - span, now).unwrap_or_default()),
        Err(_) => (vec![], vec![]),
    };
    let (pts, n_store, n_old) = merged(store_pts, legacy_points(samples, &id), now - span, now);
    card(ui, |ui| {
        ui.label(RichText::new(&label).size(15.0).strong());
        // where the points come from and how far back they go, always
        let first = pts.first().map(|p| p.at_ms);
        let source = match (n_store > 0, n_old > 0) {
            (true, true) => crate::i18n::trf("From the recorded history and the older samples file (one reading a minute), going back to {}.", &[&when(first.unwrap_or(now))]),
            (true, false) => crate::i18n::trf("From the recorded history, going back to {}.", &[&when(first.unwrap_or(now))]),
            (false, true) => crate::i18n::trf("From the older samples file (one reading a minute), going back to {}.", &[&when(first.unwrap_or(now))]),
            _ => String::new(),
        };
        if !source.is_empty() {
            dim(ui, source);
        }
        if pts.len() < 3 {
            dim(ui, if env.recording { "Not enough readings in this span yet." } else { "Only the readings since this window opened exist: turn on the history switch above to keep it." });
        } else {
            let data = resample(&pts, now - span, now, 240);
            let max = data.iter().cloned().fold(0.0_f32, f32::max).max(1e-3);
            let f = move |v: f32| fmt(v as f64, unit);
            line_chart_t(ui, &[Series { data: &data, color: c_accent(), name: &label }], max * 1.1, 160.0, 240, &f, span as f32 / 1000.0 / 240.0);
            let (lo, hi) = (pts.iter().map(|p| p.min).fold(f64::MAX, f64::min), pts.iter().map(|p| p.max).fold(f64::MIN, f64::max));
            let avg = pts.iter().map(|p| p.avg).sum::<f64>() / pts.len() as f64;
            // the highest point, and who was busy then (from the per-program readings the recorder writes)
            if let Some(pk) = store.lock().ok().and_then(|g| nemo_monitor_core::peak::find(&g, &id, now - span, now)) {
                ui.add_space(S1);
                ui.add(eframe::egui::Label::new(RichText::new(crate::i18n::trf("Highest at {}: {}.", &[&when(pk.at_ms), &fmt(pk.value, unit)])).strong()).wrap());
                if pk.by_cpu.is_empty() && pk.by_mem.is_empty() {
                    dim(ui, tr(if env.recording { "No program readings were recorded at that moment." } else { "Turn on the history switch to record which programs were busy at moments like this." }));
                } else {
                    if !pk.by_cpu.is_empty() {
                        let l: Vec<String> = pk.by_cpu.iter().map(|(n, v)| format!("{n} {v:.0} %")).collect();
                        ui.add(eframe::egui::Label::new(format!("{} {}", tr("Busiest then:"), l.join(", "))).wrap());
                    }
                    if !pk.by_mem.is_empty() {
                        let l: Vec<String> = pk.by_mem.iter().map(|(n, v)| format!("{n} {}", nemo_monitor_core::metric::bytes(*v))).collect();
                        ui.add(eframe::egui::Label::new(format!("{} {}", tr("Most memory then:"), l.join(", "))).wrap());
                    }
                }
            }
            match level {
                Level::Beginner => dim(ui, crate::i18n::trf("Usually around {}, at worst {}.", &[&fmt(avg, unit), &fmt(hi, unit)])),
                Level::Intermediate => dim(ui, format!("lowest {} · average {} · highest {}", fmt(lo, unit), fmt(avg, unit), fmt(hi, unit))),
                Level::Advanced => {
                    let mut v: Vec<f64> = pts.iter().map(|p| p.avg).collect();
                    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let p95 = v.get(((v.len() as f64) * 0.95) as usize).copied().unwrap_or(hi);
                    dim(ui, format!("min {} · avg {} · p95 {} · max {} · {} points · id {}", fmt(lo, unit), fmt(avg, unit), fmt(p95, unit), fmt(hi, unit), pts.len(), id));
                }
            }
        }
    });
    ui.add_space(S3);
    section(ui, crate::icons::Icon::History, "What happened in this span");
    if events.is_empty() {
        dim(ui, "No events recorded in this span. (Crashes, failures, heat and changes the desktop reports appear here once something is recording.)");
    }
    card(ui, |ui| {
        for e in events.iter().rev().take(60) {
            ui.horizontal_wrapped(|ui| {
                ui.label(mono(when(e.at_ms)));
                let c = match e.severity.as_str() {
                    "error" => c_bad(),
                    "warning" => c_warn(),
                    _ => c_info(),
                };
                pill(ui, &e.kind, c);
                ui.label(RichText::new(&e.title).strong());
                if !e.detail.is_empty() && level != Level::Beginner {
                    ui.label(RichText::new(&e.detail).color(c_dim()));
                }
                if level == Level::Advanced {
                    ui.label(mono(format!("{} · {}", e.source, e.key)));
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(at: i64, v: f64) -> Point {
        Point { at_ms: at, avg: v, min: v, max: v }
    }

    #[test]
    fn resampling_averages_each_step_and_repeats_across_gaps() {
        let pts = [p(100, 1.0), p(150, 3.0), p(900, 10.0)];
        let r = resample(&pts, 0, 1000, 10);
        assert_eq!(r.len(), 9, "step 0 has no reading yet and is dropped");
        assert_eq!(r[0], 2.0, "the average of the two points in step 1");
        assert_eq!(r[1], 2.0, "a gap repeats the one before");
        assert_eq!(r[8], 10.0);
    }

    #[test]
    fn steps_before_the_first_reading_are_dropped_not_drawn_as_zero() {
        let r = resample(&[p(800, 5.0), p(900, 7.0)], 0, 1000, 10);
        assert!(r.iter().all(|v| !v.is_nan()));
        assert_eq!(r.len(), 2, "only the steps from the first reading on");
        assert!(resample(&[], 0, 1000, 10).is_empty());
        assert!(resample(&[p(1, 1.0)], 5, 5, 10).is_empty());
    }

    #[test]
    fn older_samples_fill_only_the_time_before_the_first_recorded_reading() {
        let smp = |ts: u64, cpu: f32| nemo_monitor_core::history::Sample { ts, cpu, mem: 50.0, load1: 1.0, psi: -1.0, ..Default::default() };
        let old = legacy_points(&[smp(100, 5.0), smp(160, 6.0), smp(400, 7.0)], "legacy.cpu");
        assert_eq!(old.len(), 3);
        let rec = vec![p(300_000, 9.0)];
        let (all, n_store, n_old) = merged(rec, old, 0, 1_000_000);
        assert_eq!((n_store, n_old, all.len()), (1, 2, 3), "the sample at 400 s overlaps the recording and is dropped");
        assert!(all.windows(2).all(|w| w[0].at_ms <= w[1].at_ms), "in time order");
        assert!(legacy_points(&[smp(1, 1.0)], "mem.psi.some.avg10").is_empty(), "a reading the old file did not record is not invented");
    }

    #[test]
    fn the_choices_follow_the_readings_the_machine_has() {
        use nemo_monitor_core::metric::Metric;
        let mut env = Env::default();
        assert!(choices(&env, &[]).is_empty());
        env.latest = vec![Metric::ok("cpu.load1", "l", 1.0, Unit::Count, "t", 1), Metric::ok("temp.coretemp.package_id_0", "t", 50.0, Unit::Celsius, "t", 1), Metric::ok("disk.nvme0n1.util_pct", "d", 2.0, Unit::Percent, "t", 1), Metric::gone("bat.power_w", "b", Unit::Watt, "t", "x", 1)];
        let c = choices(&env, &[]);
        let ids: Vec<&str> = c.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(ids, ["cpu.load1", "temp.coretemp.package_id_0", "disk.nvme0n1.util_pct"], "an unavailable reading is not offered as a chart");
    }
}
