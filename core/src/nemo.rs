//! The desktop's own health, read through the versioned JSON of `nemo-shell` (`health --json`, `doctor --json`, `resilience --json`).
//! The rules live once, in the shell; this module only asks, parses and says honestly when it could not: no Nemo shell found, a newer schema than
//! this monitor knows, an answer that is not JSON. "Could not check" is a state, never "all fine".

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// the version of the JSON this monitor reads; a larger number in the answer means "update the monitor"
pub const SCHEMA: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sev {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub id: String,
    pub sev: Sev,
    pub what: String,
    pub why: String,
    pub fix: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Health {
    pub at: u64,
    /// worst first, then in the order the shell gave them
    pub findings: Vec<Finding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    Ok,
    Note,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub st: St,
    pub name: String,
    pub detail: String,
    pub fix: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doctor {
    pub at: u64,
    pub problems: u32,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Exit {
    pub at: u64,
    pub code: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panic {
    pub at: u64,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    /// the number `nemo-shell config restore N` takes
    pub n: u32,
    pub at: u64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resilience {
    pub at: u64,
    pub safe_mode: bool,
    pub startup_ms: Option<u64>,
    pub exits: Vec<Exit>,
    pub panics: Vec<Panic>,
    pub snapshots: Vec<Snap>,
    pub last_good: bool,
    pub broken_files: Vec<String>,
    pub session_units: String,
}

/// why an answer is missing
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// no `nemo-shell` on this computer: the monitor then says it is not on a Nemo desktop
    NoNemo,
    /// it ran and failed, or took too long
    Failed(String),
    /// the answer is from a newer Nemo than this monitor understands
    Newer(u64),
    /// the answer is not in the format at all: an older Nemo, which does not know `--json` (it prints the plain text, or an old list)
    Old,
    /// not JSON, or not the shape that was promised
    Bad(String),
}

impl Problem {
    /// a sentence for the person
    pub fn say(&self) -> String {
        match self {
            Problem::NoNemo => "This computer has no Nemo shell, so there is no desktop health to show.".into(),
            Problem::Failed(e) if e.contains("printed nothing") => "Nemo's health check printed nothing: an older Nemo does not know this command (nemo update), or it failed.".into(),
            Problem::Failed(e) => format!("Nemo's health check did not answer: {e}"),
            Problem::Old => "This Nemo is older than the monitor and cannot report its health as data yet: update Nemo (nemo update).".into(),
            Problem::Newer(n) => format!("Nemo answered in a newer format (schema {n}) than this monitor reads (schema {SCHEMA}): update Nemo Monitor."),
            Problem::Bad(e) => format!("Nemo's answer could not be read: {e}"),
        }
    }
}

fn json(text: &str) -> Result<serde_json::Value, Problem> {
    let t = text.trim();
    let v: serde_json::Value = match serde_json::from_str(t) {
        Ok(v) => v,
        // text that is not JSON at all is an older Nemo's plain output; something that starts like JSON and breaks is a damaged answer
        Err(_) if !(t.starts_with('{') || t.starts_with('[')) => return Err(Problem::Old),
        Err(e) => return Err(Problem::Bad(e.to_string())),
    };
    match v.get("schema").and_then(|s| s.as_u64()) {
        Some(n) if n > SCHEMA => Err(Problem::Newer(n)),
        Some(n) if n >= 1 => Ok(v),
        // JSON without a schema number: the first version of `health --json` was a bare list
        _ => Err(Problem::Old),
    }
}

fn s(v: &serde_json::Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}
fn n(v: &serde_json::Value, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_u64()).unwrap_or(0)
}
fn arr<'a>(v: &'a serde_json::Value, k: &str) -> &'a [serde_json::Value] {
    v.get(k).and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[])
}

pub fn parse_health(text: &str) -> Result<Health, Problem> {
    let v = json(text)?;
    let mut findings: Vec<Finding> = arr(&v, "findings")
        .iter()
        .map(|f| Finding {
            id: s(f, "id"),
            sev: match s(f, "severity").as_str() {
                "error" => Sev::Error,
                "warning" => Sev::Warning,
                _ => Sev::Info,
            },
            what: s(f, "what"),
            why: s(f, "why"),
            fix: s(f, "fix"),
        })
        .collect();
    // worst first; the sort is stable, so equals keep the shell's order
    findings.sort_by_key(|f| std::cmp::Reverse(f.sev));
    Ok(Health { at: n(&v, "at"), findings })
}

pub fn parse_doctor(text: &str) -> Result<Doctor, Problem> {
    let v = json(text)?;
    let sections = arr(&v, "sections")
        .iter()
        .map(|sec| Section {
            title: s(sec, "title"),
            rows: arr(sec, "rows")
                .iter()
                .map(|r| Row {
                    st: match s(r, "status").as_str() {
                        "ok" => St::Ok,
                        "bad" => St::Bad,
                        "warn" => St::Warn,
                        _ => St::Note,
                    },
                    name: s(r, "name"),
                    detail: s(r, "detail"),
                    fix: s(r, "fix"),
                })
                .collect(),
        })
        .collect();
    Ok(Doctor { at: n(&v, "at"), problems: n(&v, "problems") as u32, sections })
}

pub fn parse_resilience(text: &str) -> Result<Resilience, Problem> {
    let v = json(text)?;
    Ok(Resilience {
        at: n(&v, "at"),
        safe_mode: v.get("safe_mode").and_then(|x| x.as_bool()).unwrap_or(false),
        startup_ms: v.get("startup_ms").and_then(|x| x.as_u64()),
        exits: arr(&v, "exits").iter().map(|e| Exit { at: n(e, "at"), code: e.get("code").and_then(|c| c.as_i64()).unwrap_or(0) as i32 }).collect(),
        panics: arr(&v, "panics").iter().map(|p| Panic { at: n(p, "at"), message: s(p, "message") }).collect(),
        snapshots: arr(&v, "snapshots").iter().map(|x| Snap { n: n(x, "n") as u32, at: n(x, "at"), reason: s(x, "reason") }).collect(),
        last_good: v.get("last_good").and_then(|x| x.as_bool()).unwrap_or(false),
        broken_files: arr(&v, "broken_files").iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        session_units: s(&v, "session_units"),
    })
}

/// the `nemo-shell` of this computer: on PATH, or where the installer puts it
pub fn find_cli() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("nemo-shell")).find(|f| f.is_file()));
    on_path.or_else(|| {
        let home = nemo_px::paths::home();
        [home.join(".local/bin/nemo-shell"), PathBuf::from("/usr/local/bin/nemo-shell"), PathBuf::from("/usr/bin/nemo-shell")].into_iter().find(|f| f.is_file())
    })
}

/// run `nemo-shell ARGS` and return its standard output; a non-zero exit is fine when it printed something (health and doctor exit 1 on findings)
pub fn run_cli(args: &[&str], timeout: Duration) -> Result<String, Problem> {
    let exe = find_cli().ok_or(Problem::NoNemo)?;
    run_exe(&exe, args, timeout)
}

/// the same with the program named (tested with stand-ins that hang, print nothing, or exit 1 with an answer)
pub fn run_exe(exe: &std::path::Path, args: &[&str], timeout: Duration) -> Result<String, Problem> {
    let mut child = Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| Problem::Failed(e.to_string()))?;
    let mut out = child.stdout.take().ok_or_else(|| Problem::Failed("no output".into()))?;
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut b = String::new();
        let _ = out.read_to_string(&mut b);
        b
    });
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Problem::Failed(format!("no answer in {} s", timeout.as_secs())));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(Problem::Failed(e.to_string())),
        }
    }
    let text = reader.join().unwrap_or_default();
    if text.trim().is_empty() {
        return Err(Problem::Failed("it printed nothing".into()));
    }
    Ok(text)
}

/// everything the Health page shows, with each part's own state
#[derive(Clone, Debug)]
pub struct Fetched {
    pub health: Result<Health, Problem>,
    pub doctor: Result<Doctor, Problem>,
    pub resilience: Result<Resilience, Problem>,
    /// how long the three calls took, in milliseconds (the monitor's own cost is part of what it shows)
    pub took_ms: u128,
}

pub fn fetch() -> Fetched {
    let t0 = Instant::now();
    let t = Duration::from_secs(25);
    let health = run_cli(&["health", "--json"], t).and_then(|x| parse_health(&x));
    let doctor = run_cli(&["doctor", "--json"], t).and_then(|x| parse_doctor(&x));
    let resilience = run_cli(&["resilience", "--json"], t).and_then(|x| parse_resilience(&x));
    Fetched { health, doctor, resilience, took_ms: t0.elapsed().as_millis() }
}

/// the worst severity among the findings: None when there are none (or no answer: the caller says that separately)
pub fn worst(h: &Health) -> Option<Sev> {
    h.findings.iter().map(|f| f.sev).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEALTH: &str = include_str!("../tests/fixtures/health.json");
    const DOCTOR: &str = include_str!("../tests/fixtures/doctor.json");
    const RESILIENCE: &str = include_str!("../tests/fixtures/resilience.json");

    #[test]
    fn the_real_answers_of_a_nemo_desktop_are_read() {
        let h = parse_health(HEALTH).unwrap();
        assert!(h.at > 1_700_000_000);
        assert!(h.findings.iter().all(|f| !f.id.is_empty() && !f.what.is_empty()), "every finding names itself");
        let d = parse_doctor(DOCTOR).unwrap();
        assert!(d.sections.iter().any(|s| s.title.to_lowercase().contains("program")), "the programs section is there");
        assert!(d.sections.iter().all(|s| !s.rows.is_empty()), "no empty sections");
        let r = parse_resilience(RESILIENCE).unwrap();
        assert!(r.snapshots.iter().enumerate().all(|(i, s)| s.n as usize == i + 1), "snapshots are numbered the way restore takes them");
    }

    #[test]
    fn findings_are_worst_first_and_equals_keep_their_order() {
        let t = r#"{"schema":1,"at":5,"findings":[
            {"id":"a","severity":"info","what":"a","why":"","fix":""},
            {"id":"b","severity":"error","what":"b","why":"w","fix":"f"},
            {"id":"c","severity":"warning","what":"c","why":"","fix":""},
            {"id":"d","severity":"info","what":"d","why":"","fix":""}]}"#;
        let h = parse_health(t).unwrap();
        assert_eq!(h.findings.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a", "d"]);
        assert_eq!(worst(&h), Some(Sev::Error));
        assert_eq!(worst(&parse_health(r#"{"schema":1,"at":1,"findings":[]}"#).unwrap()), None);
    }

    #[test]
    fn a_newer_schema_a_missing_one_and_garbage_are_each_said_not_hidden() {
        assert_eq!(parse_health(r#"{"schema":2,"at":1,"findings":[]}"#).unwrap_err(), Problem::Newer(2));
        assert_eq!(parse_health(r#"{"at":1,"findings":[]}"#).unwrap_err(), Problem::Old, "no schema number");
        assert_eq!(parse_health(r#"[{"id":"disk"}]"#).unwrap_err(), Problem::Old, "the first version printed a bare list");
        assert_eq!(parse_doctor(" ▪ PROGRAMS\n   ✓ niri").unwrap_err(), Problem::Old, "an older Nemo prints its text");
        assert!(matches!(parse_doctor(r#"{"schema":1,"sections":["#), Err(Problem::Bad(_))), "a damaged answer is not an old one");
        assert_eq!(parse_resilience("").unwrap_err(), Problem::Old);
        assert!(Problem::Old.say().contains("update Nemo"));
        assert!(Problem::Failed("it printed nothing".into()).say().contains("older Nemo"));
        assert!(Problem::Newer(3).say().contains("update Nemo Monitor"));
        assert!(Problem::NoNemo.say().contains("no Nemo shell"));
    }

    #[test]
    fn unknown_fields_and_unknown_statuses_are_tolerated() {
        // a newer shell of the same schema may add fields and statuses: the monitor keeps working
        let t = r#"{"schema":1,"at":1,"problems":0,"future":true,"sections":[{"title":"t","extra":1,"rows":[{"status":"brand-new","name":"n","detail":"d","fix":"","more":2}]}]}"#;
        let d = parse_doctor(t).unwrap();
        assert_eq!(d.sections[0].rows[0].st, St::Note, "an unknown status is a note, not a crash and not a fault");
    }

    #[test]
    fn resilience_reads_nulls_and_lists() {
        let t = r#"{"schema":1,"at":9,"safe_mode":true,"startup_ms":null,"exits":[{"at":3,"code":139}],"panics":[{"at":3,"message":"boom"}],"snapshots":[{"n":1,"at":2,"reason":"auto"}],"last_good":true,"broken_files":["/x"],"session_units":"inactive"}"#;
        let r = parse_resilience(t).unwrap();
        assert_eq!((r.safe_mode, r.startup_ms, r.exits[0].code, r.panics[0].message.as_str(), r.snapshots[0].n, r.last_good), (true, None, 139, "boom", 1, true));
        assert_eq!((r.broken_files.as_slice(), r.session_units.as_str()), (&["/x".to_string()][..], "inactive"));
    }

    #[test]
    fn a_program_that_hangs_is_stopped_and_one_that_prints_nothing_is_said() {
        let d = std::env::temp_dir().join(format!("nemo-monitor-cli-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let fake = d.join("nemo-shell");
        std::fs::write(&fake, "#!/bin/sh\nsleep 5\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        // another test thread may fork while the script is being written, which makes exec fail once with "Text file busy": try again
        let run = |args: &[&str], t: Duration| {
            for _ in 0..20 {
                let r = run_exe(&fake, args, t);
                if !matches!(&r, Err(Problem::Failed(m)) if m.to_lowercase().contains("busy")) {
                    return r;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            run_exe(&fake, args, t)
        };
        let t0 = Instant::now();
        let r = run(&["health", "--json"], Duration::from_millis(300));
        assert!(matches!(&r, Err(Problem::Failed(m)) if m.contains("no answer")), "{r:?}");
        assert!(t0.elapsed() < Duration::from_secs(3), "stopped at the timeout, not after the sleep");
        std::fs::write(&fake, "#!/bin/sh\nexit 1\n").unwrap();
        assert!(matches!(run(&["health", "--json"], Duration::from_secs(2)), Err(Problem::Failed(m)) if m.contains("nothing")));
        // a non-zero exit with output is fine: health and doctor exit 1 when they have something to say
        std::fs::write(&fake, "#!/bin/sh\necho '{\"schema\":1,\"at\":1,\"findings\":[]}'\nexit 1\n").unwrap();
        assert!(run(&["health", "--json"], Duration::from_secs(2)).and_then(|x| parse_health(&x)).is_ok());
        assert!(matches!(run_exe(&d.join("absent"), &[], Duration::from_secs(1)), Err(Problem::Failed(_))), "a program that is not there is a failure with a reason");
        let _ = std::fs::remove_dir_all(&d);
    }
}
