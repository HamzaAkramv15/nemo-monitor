//! Anomaly flags: a reading is compared with what it usually is at this hour of the day (the median of the last two weeks at that hour, and its spread),
//! and flagged only when it stays far from that for ten minutes. A normal burst (a build, a video call) lasts less, or is usual at that hour, and flags nothing.
//! No history, no flag: the answer is "not enough history", never a guess.

use crate::store::{Point, Store};

#[derive(Clone, Debug, PartialEq)]
pub struct Anomaly {
    pub id: String,
    pub now: f64,
    /// the usual value at this hour
    pub typical: f64,
    /// the usual spread (median absolute deviation, scaled to a standard deviation)
    pub spread: f64,
    /// how long it has been this far from usual, in minutes
    pub minutes: f64,
    pub higher: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Usual,
    Unusual(Anomaly),
    /// less than a week of readings at this hour: no baseline to compare with
    NotEnoughHistory,
}

/// this computer's offset from UTC in seconds, from the local time of now (so the "hour of the day" in a baseline is the person's hour)
pub fn tz_offset_s() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let tm = nemo_px::time::local_tm(now);
    let local = tm.hour as i64 * 3600 + tm.min as i64 * 60 + tm.sec as i64;
    let mut off = local - now.rem_euclid(86_400);
    if off > 14 * 3600 {
        off -= 86_400;
    }
    if off < -12 * 3600 {
        off += 86_400;
    }
    off
}

pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

fn hour(at_ms: i64, tz_s: i64) -> i64 {
    (((at_ms / 1000 + tz_s) % 86_400 + 86_400) % 86_400) / 3600
}

/// how far `now` must be from the median, in spreads, to count as unusual
const FAR: f64 = 4.0;
/// how long it must stay that far
const LONG_MIN: f64 = 10.0;

pub fn check(store: &Store, id: &str, now_ms: i64, tz_s: i64) -> Verdict {
    let day = 86_400_000;
    let pts: Vec<Point> = store.series(id, now_ms - 14 * day, now_ms, 20_000).unwrap_or_default();
    let h = hour(now_ms, tz_s);
    let near = |p: &Point| { let d = (hour(p.at_ms, tz_s) - h).rem_euclid(24); d == 0 || d == 1 || d == 23 };
    // the baseline: the same hours of the earlier days, not the last two hours (they are what is being judged)
    let base: Vec<f64> = pts.iter().filter(|p| p.at_ms < now_ms - 2 * 3_600_000 && near(p)).map(|p| p.avg).collect();
    let distinct_days = pts.iter().filter(|p| p.at_ms < now_ms - 2 * 3_600_000 && near(p)).map(|p| p.at_ms / day).collect::<std::collections::BTreeSet<_>>().len();
    if base.len() < 30 || distinct_days < 5 {
        return Verdict::NotEnoughHistory;
    }
    let med = median(&mut base.clone()).unwrap_or(0.0);
    let mut dev: Vec<f64> = base.iter().map(|x| (x - med).abs()).collect();
    let mad = median(&mut dev).unwrap_or(0.0) * 1.4826;
    // a flat metric has no spread: do not let a tiny wobble look like a storm
    let spread = mad.max(med.abs() * 0.05).max(1e-6);
    let recent: Vec<&Point> = pts.iter().filter(|p| p.at_ms >= now_ms - 15 * 60_000).collect();
    let Some(last) = recent.last() else { return Verdict::NotEnoughHistory };
    let far = |p: &Point| (p.avg - med).abs() > FAR * spread;
    let higher = last.avg > med;
    if !far(last) {
        return Verdict::Usual;
    }
    // how long: walk back while the points stay far in the same direction
    let mut since = last.at_ms;
    for p in recent.iter().rev() {
        if far(p) && (p.avg > med) == higher {
            since = p.at_ms;
        } else {
            break;
        }
    }
    let minutes = (last.at_ms - since) as f64 / 60_000.0;
    if minutes >= LONG_MIN {
        Verdict::Unusual(Anomaly { id: id.to_string(), now: last.avg, typical: med, spread, minutes, higher })
    } else {
        Verdict::Usual
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metric::{Metric, Unit};

    const DAY: u64 = 86_400_000;

    /// a store with `days` days of one reading every 5 minutes around `level` (a small wobble), plus the last 30 minutes at `recent` (every minute)
    fn seeded(days: u64, level: f64, recent: f64) -> (Store, i64) {
        let mut s = Store::in_memory();
        let now = 20 * DAY + 12 * 3_600_000; // noon UTC of day 20
        let mut v = vec![];
        for d in 1..=days {
            for k in 0..288u64 {
                let at = now - d * DAY - 12 * 3_600_000 + k * 300_000;
                v.push(Metric::ok("cpu.load1", "l", level + ((k % 7) as f64 - 3.0) * 0.05, Unit::Count, "t", at));
            }
        }
        for k in 0..30u64 {
            v.push(Metric::ok("cpu.load1", "l", recent, Unit::Count, "t", now - (30 - k) * 60_000));
        }
        s.append(&v).unwrap();
        (s, now as i64)
    }

    #[test]
    fn without_a_week_of_history_there_is_no_baseline_and_no_guess() {
        let (s, now) = seeded(2, 1.0, 9.0);
        assert_eq!(check(&s, "cpu.load1", now, 0), Verdict::NotEnoughHistory);
        assert_eq!(check(&Store::in_memory(), "cpu.load1", now, 0), Verdict::NotEnoughHistory);
    }

    #[test]
    fn a_usual_value_flags_nothing() {
        let (s, now) = seeded(10, 1.0, 1.02);
        assert_eq!(check(&s, "cpu.load1", now, 0), Verdict::Usual);
    }

    #[test]
    fn a_value_far_from_usual_for_half_an_hour_is_flagged_with_its_baseline() {
        let (s, now) = seeded(10, 1.0, 9.0);
        match check(&s, "cpu.load1", now, 0) {
            Verdict::Unusual(a) => {
                assert!(a.higher);
                assert!((a.typical - 1.0).abs() < 0.1, "the usual value at this hour: {}", a.typical);
                assert!(a.minutes >= 10.0, "it has lasted {} min", a.minutes);
                assert_eq!(a.now, 9.0);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_short_burst_is_not_flagged() {
        // the last 5 minutes high, the 25 before usual
        let (mut s, now) = seeded(10, 1.0, 1.0);
        let burst: Vec<Metric> = (0..5u64).map(|k| Metric::ok("cpu.load1", "l", 12.0, Unit::Count, "t", (now as u64) - (5 - k) * 60_000 + 1)).collect();
        s.append(&burst).unwrap();
        assert_eq!(check(&s, "cpu.load1", now, 0), Verdict::Usual, "five minutes of a build is a burst, not an anomaly");
    }

    #[test]
    fn the_hour_of_day_is_what_is_compared_not_the_whole_day() {
        // busy every day at noon (the hour being judged), calm otherwise: a busy noon now is usual
        let mut s = Store::in_memory();
        let now = 20 * DAY + 12 * 3_600_000;
        let mut v = vec![];
        for d in 1..=10u64 {
            for k in 0..288u64 {
                let at = now - d * DAY - 12 * 3_600_000 + k * 300_000;
                let hr = (at / 3_600_000) % 24;
                let level = if hr == 11 || hr == 12 || hr == 13 { 8.0 } else { 1.0 };
                v.push(Metric::ok("cpu.load1", "l", level + ((k % 5) as f64 - 2.0) * 0.1, Unit::Count, "t", at));
            }
        }
        for k in 0..30u64 {
            v.push(Metric::ok("cpu.load1", "l", 8.0, Unit::Count, "t", now - (30 - k) * 60_000));
        }
        s.append(&v).unwrap();
        assert_eq!(check(&s, "cpu.load1", now as i64, 0), Verdict::Usual, "8.0 at noon is what noon looks like here");
    }

    #[test]
    fn the_time_zone_offset_is_a_real_one() {
        let o = tz_offset_s();
        assert!((-12 * 3600..=14 * 3600).contains(&o), "{o}");
        assert_eq!(o % 900, 0, "offsets come in quarter hours");
    }

    #[test]
    fn the_median_and_the_hour_helpers() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&mut [4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&mut []), None);
        assert_eq!(hour(0, 0), 0);
        assert_eq!(hour(3_600_000 * 13, 0), 13);
        assert_eq!(hour(0, 7200), 2, "a time zone shifts the hour");
        assert_eq!(hour(0, -3600), 23, "and wraps below zero");
    }
}
