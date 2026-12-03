//! "What changed since yesterday?": a short list of what is different now from about a day ago: apps and services that start with the computer, services that
//! failed or recovered, and how memory behaved.
//!
//! The comparison needs something from yesterday. Memory comes from the samples already kept (the older samples file or the recorded history). The start-up list
//! and the failed services are kept as one small note per day (`snapshots.json`: only the NAMES of start-up entries and failed services, no usage), written only
//! while the history switch is on and deleted with the history: nothing is kept behind the person's back.

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// when it was taken, seconds since 1970
    pub at: u64,
    /// the apps and services the person added that start with the computer
    pub startup: Vec<String>,
    /// the services that were in the failed state
    pub failed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    StartupAdded(String),
    StartupRemoved(String),
    ServiceFailed(String),
    ServiceRecovered(String),
    /// how memory behaved: average share in use and average waiting-for-memory, yesterday's day and the day before it
    Memory { used_now: f32, used_before: f32, waiting_now: Option<f32>, waiting_before: Option<f32> },
}

pub fn path() -> PathBuf {
    crate::history::dir().join("snapshots.json")
}

pub fn to_json(list: &[Snapshot]) -> String {
    serde_json::to_string(&list.iter().map(|s| serde_json::json!({ "at": s.at, "startup": s.startup, "failed": s.failed })).collect::<Vec<_>>()).unwrap_or_default()
}

pub fn parse(text: &str) -> Vec<Snapshot> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return vec![] };
    let strs = |x: Option<&serde_json::Value>| -> Vec<String> { x.and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect()).unwrap_or_default() };
    v.as_array().map(|a| a.iter().filter_map(|e| Some(Snapshot { at: e.get("at")?.as_u64()?, startup: strs(e.get("startup")), failed: strs(e.get("failed")) })).collect()).unwrap_or_default()
}

pub fn load() -> Vec<Snapshot> {
    std::fs::read_to_string(path()).map(|t| parse(&t)).unwrap_or_default()
}

/// remove the note (the history's own deletion calls this too)
pub fn forget() {
    let _ = std::fs::remove_file(path());
}

const DAY: u64 = 86_400;

/// add `now` to the notes when the last one is at least 20 hours old; keep two weeks. Returns the list to write (None: nothing to write).
pub fn with_new(mut list: Vec<Snapshot>, now: Snapshot) -> Option<Vec<Snapshot>> {
    if list.last().is_some_and(|l| now.at.saturating_sub(l.at) < 20 * 3600) {
        return None;
    }
    list.push(now);
    let keep_from = list.last().map(|l| l.at.saturating_sub(14 * DAY)).unwrap_or(0);
    list.retain(|s| s.at >= keep_from);
    Some(list)
}

pub fn save(list: &[Snapshot]) -> std::io::Result<()> {
    let f = path();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, to_json(list))?;
    std::fs::rename(tmp, f)
}

/// the note closest to "a day before `now`", at least 12 and at most 60 hours old (None: nothing to compare with)
pub fn baseline(list: &[Snapshot], now: u64) -> Option<&Snapshot> {
    list.iter().filter(|s| now.saturating_sub(s.at) >= 12 * 3600 && now.saturating_sub(s.at) <= 60 * 3600).min_by_key(|s| (now.saturating_sub(s.at) as i64 - DAY as i64).unsigned_abs())
}

pub fn compare(old: &Snapshot, now: &Snapshot) -> Vec<Change> {
    let mut out = vec![];
    for s in &now.startup {
        if !old.startup.contains(s) {
            out.push(Change::StartupAdded(s.clone()));
        }
    }
    for s in &old.startup {
        if !now.startup.contains(s) {
            out.push(Change::StartupRemoved(s.clone()));
        }
    }
    for s in &now.failed {
        if !old.failed.contains(s) {
            out.push(Change::ServiceFailed(s.clone()));
        }
    }
    for s in &old.failed {
        if !now.failed.contains(s) {
            out.push(Change::ServiceRecovered(s.clone()));
        }
    }
    out
}

/// memory over the last 24 hours against the 24 hours before: (used %, waiting %) means. Needs at least an hour of readings in each; otherwise None.
pub fn memory_change(samples: &[crate::history::Sample], now: u64) -> Option<Change> {
    let mean = |from: u64, to: u64| -> Option<(f32, Option<f32>, usize)> {
        let v: Vec<&crate::history::Sample> = samples.iter().filter(|s| s.ts >= from && s.ts < to).collect();
        if v.is_empty() {
            return None;
        }
        let used = v.iter().map(|s| s.mem).sum::<f32>() / v.len() as f32;
        let w: Vec<f32> = v.iter().filter(|s| s.psi >= 0.0).map(|s| s.psi).collect();
        Some((used, if w.is_empty() { None } else { Some(w.iter().sum::<f32>() / w.len() as f32) }, v.len()))
    };
    let (a, b) = (mean(now.saturating_sub(DAY), now)?, mean(now.saturating_sub(2 * DAY), now.saturating_sub(DAY))?);
    if a.2 < 60 || b.2 < 60 {
        return None;
    }
    Some(Change::Memory { used_now: a.0, used_before: b.0, waiting_now: a.1, waiting_before: b.1 })
}

/// is the memory change worth saying: used share moved by 8 points or more, or waiting for memory went from under 2 % to over 5 % (or the reverse)
pub fn memory_matters(c: &Change) -> bool {
    match c {
        Change::Memory { used_now, used_before, waiting_now, waiting_before } => {
            (used_now - used_before).abs() >= 8.0 || matches!((waiting_now, waiting_before), (Some(n), Some(b)) if (*n >= 5.0 && *b < 2.0) || (*b >= 5.0 && *n < 2.0))
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(at: u64, startup: &[&str], failed: &[&str]) -> Snapshot {
        Snapshot { at, startup: startup.iter().map(|s| s.to_string()).collect(), failed: failed.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn what_is_added_removed_failed_and_recovered_is_named() {
        let c = compare(&snap(0, &["a", "b"], &["x"]), &snap(1, &["b", "c"], &["y"]));
        assert_eq!(c, vec![Change::StartupAdded("c".into()), Change::StartupRemoved("a".into()), Change::ServiceFailed("y".into()), Change::ServiceRecovered("x".into())]);
        assert!(compare(&snap(0, &["a"], &[]), &snap(1, &["a"], &[])).is_empty(), "nothing changed, nothing said");
    }

    #[test]
    fn one_note_a_day_two_weeks_kept_and_the_baseline_is_about_a_day_old() {
        let d = DAY;
        let mut l = vec![];
        for i in 0..20u64 {
            if let Some(n) = with_new(l.clone(), snap(i * d, &[], &[])) {
                l = n;
            }
        }
        assert_eq!(l.len(), 15, "the last 14 days and today");
        assert!(with_new(l.clone(), snap(19 * d + 3600, &[], &[])).is_none(), "an hour later adds nothing");
        let now = 19 * d + 2 * 3600;
        assert_eq!(baseline(&l, now).unwrap().at, 18 * d, "yesterday's note");
        assert!(baseline(&l[..1], 1000 * d).is_none(), "an old note is not yesterday");
        assert!(baseline(&[], now).is_none());
    }

    #[test]
    fn notes_read_back_and_a_broken_file_is_empty() {
        let l = vec![snap(5, &["a b"], &["u.service"])];
        assert_eq!(parse(&to_json(&l)), l);
        assert!(parse("not json").is_empty());
        assert!(parse("[{\"startup\":[]}]").is_empty(), "an entry without a time is dropped");
    }

    #[test]
    fn memory_is_compared_only_with_enough_readings_and_only_said_when_it_moved() {
        let now = 10 * DAY;
        let mk = |from: u64, n: u64, mem: f32, psi: f32| (0..n).map(move |i| crate::history::Sample { ts: from + i * 60, mem, psi, ..Default::default() });
        let mut s: Vec<_> = mk(now - 2 * DAY, 600, 40.0, 0.5).collect();
        s.extend(mk(now - DAY, 600, 62.0, 6.0));
        let c = memory_change(&s, now).unwrap();
        assert!(memory_matters(&c), "{c:?}");
        let mut flat: Vec<_> = mk(now - 2 * DAY, 600, 50.0, 0.5).collect();
        flat.extend(mk(now - DAY, 600, 52.0, 0.7));
        assert!(!memory_matters(&memory_change(&flat, now).unwrap()), "two points is not a change");
        assert!(memory_change(&s[..100], now).is_none(), "not enough readings");
    }
}
