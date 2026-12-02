//! Events: things that happened to the machine, turned into rows of the history. Crashes and out-of-memory kills from the system's own records, the shell's
//! bad exits and panics from the desktop's resilience report, heat episodes from the throttle counter, a change of power source. Every event has a key, so the same
//! thing read again is not written twice.

use crate::data::{CrashKind, CrashReport};
use crate::nemo::Resilience;
use crate::store::Event;

pub fn from_crashes(list: &[CrashReport]) -> Vec<Event> {
    list.iter()
        .filter(|c| c.epoch > 0)
        .map(|c| Event {
            at_ms: c.epoch as i64 * 1000,
            kind: match c.kind {
                CrashKind::Jetsam => "oom",
                CrashKind::KernelPanic => "crash",
                CrashKind::AppCrash | CrashKind::UserFault => "crash",
                _ => "note",
            }
            .into(),
            severity: if matches!(c.kind, CrashKind::KernelPanic | CrashKind::Jetsam) { "error" } else { "warning" }.into(),
            title: c.headline.clone(),
            detail: c.plain.clone(),
            source: "coredump".into(),
            key: format!("{}-{}", c.process, c.epoch),
        })
        .collect()
}

/// the shell's bad exits and panics (the clean quits are not events)
pub fn from_resilience(r: &Resilience) -> Vec<Event> {
    let mut v: Vec<Event> = r
        .exits
        .iter()
        .filter(|e| e.code != 0)
        .map(|e| Event { at_ms: e.at as i64 * 1000, kind: "shell".into(), severity: "error".into(), title: format!("The desktop shell ended with status {}", e.code), detail: "niri started it again".into(), source: "shell-exits".into(), key: e.at.to_string() })
        .collect();
    v.extend(r.panics.iter().map(|p| Event { at_ms: p.at as i64 * 1000, kind: "shell".into(), severity: "error".into(), title: "The desktop shell panicked".into(), detail: p.message.clone(), source: "shell-panics".into(), key: p.at.to_string() }));
    if r.safe_mode {
        v.push(Event { at_ms: r.at as i64 * 1000, kind: "shell".into(), severity: "warning".into(), title: "The desktop is in safe mode".into(), detail: "repeated crashes: your scripts are left out until a start after none".into(), source: "safe-mode".into(), key: "on".into() });
    }
    v
}

/// the throttle counter went up between two readings: the CPU slowed itself for heat in that interval
pub fn throttle(prev: Option<f64>, now: f64, at_ms: i64) -> Option<Event> {
    let p = prev?;
    (now > p).then(|| Event { at_ms, kind: "throttle".into(), severity: "warning".into(), title: format!("The CPU slowed itself because of heat ({} times)", (now - p) as u64), detail: "the cores got too hot and were slowed down".into(), source: "thermal_throttle".into(), key: at_ms.to_string() })
}

/// the adapter was plugged in or pulled out
pub fn power_source(prev: Option<f64>, now: f64, at_ms: i64) -> Option<Event> {
    let p = prev?;
    (p != now).then(|| Event { at_ms, kind: "power".into(), severity: "info".into(), title: if now != 0.0 { "Plugged in".into() } else { "Running on the battery".into() }, detail: String::new(), source: "power_supply".into(), key: at_ms.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nemo::{Exit, Panic};

    fn crash(kind: CrashKind, epoch: u64, process: &str) -> CrashReport {
        CrashReport { when: String::new(), epoch, kind, process: process.into(), headline: format!("{process} crashed"), plain: "it was killed".into(), details: vec![], path: String::new() }
    }

    #[test]
    fn crashes_and_oom_kills_become_events_with_a_key_that_keeps_them_unique() {
        let e = from_crashes(&[crash(CrashKind::AppCrash, 100, "firefox"), crash(CrashKind::Jetsam, 200, "chrome"), crash(CrashKind::AppCrash, 0, "nothing")]);
        assert_eq!(e.len(), 2, "a report with no time is left out");
        assert_eq!((e[0].kind.as_str(), e[0].at_ms, e[0].severity.as_str()), ("crash", 100_000, "warning"));
        assert_eq!((e[1].kind.as_str(), e[1].severity.as_str()), ("oom", "error"));
        assert_eq!(e[0].key, "firefox-100");
    }

    #[test]
    fn the_shells_bad_exits_and_panics_are_events_and_clean_quits_are_not() {
        let r = Resilience { at: 5000, safe_mode: true, startup_ms: None, exits: vec![Exit { at: 10, code: 0 }, Exit { at: 20, code: 139 }], panics: vec![Panic { at: 21, message: "boom".into() }], snapshots: vec![], last_good: false, broken_files: vec![], session_units: String::new() };
        let e = from_resilience(&r);
        assert_eq!(e.len(), 3, "one bad exit, one panic, safe mode");
        assert!(e.iter().any(|x| x.title.contains("status 139")));
        assert!(e.iter().any(|x| x.detail == "boom"));
        assert!(e.iter().any(|x| x.title.contains("safe mode")));
        assert!(e.iter().all(|x| x.kind == "shell"));
    }

    #[test]
    fn heat_and_power_events_need_a_change_between_two_readings() {
        assert!(throttle(None, 5.0, 1).is_none(), "the first reading has nothing to compare");
        assert!(throttle(Some(5.0), 5.0, 1).is_none());
        let t = throttle(Some(5.0), 9.0, 1000).unwrap();
        assert!(t.title.contains("4 times"), "{}", t.title);
        assert!(power_source(Some(1.0), 1.0, 1).is_none());
        assert_eq!(power_source(Some(1.0), 0.0, 1).unwrap().title, "Running on the battery");
        assert_eq!(power_source(Some(0.0), 1.0, 1).unwrap().title, "Plugged in");
    }
}
