//! Reads macOS diagnostic reports (app crashes, Jetsam memory kills, kernel panics, resource
//! diagnostics) and the previous shutdown cause, and explains them in plain language.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::data::{CrashKind, CrashReport, ShutdownInfo};
use crate::history::{epoch_now, stamp};

fn report_dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    vec![PathBuf::from(&home).join("Library/Logs/DiagnosticReports"), PathBuf::from("/Library/Logs/DiagnosticReports")]
}

fn file_epoch(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

fn kv(details: &mut Vec<(String, String)>, k: &str, v: impl Into<String>) {
    let v = v.into();
    if !v.is_empty() {
        details.push((k.to_string(), v));
    }
}

fn explain_exception(ty: &str, sig: &str) -> String {
    let t = ty.to_uppercase();
    let s = sig.to_uppercase();
    if t.contains("BAD_ACCESS") || s.contains("SIGSEGV") || s.contains("SIGBUS") {
        "The app tried to read or write memory it does not own. That is a bug inside the app (or one of its plug-ins).".into()
    } else if t.contains("BAD_INSTRUCTION") || s.contains("SIGILL") {
        "The app hit an impossible instruction. In modern apps this is usually a built-in safety check, for example using an empty value or an out-of-range index.".into()
    } else if t.contains("BREAKPOINT") || s.contains("SIGTRAP") {
        "A built-in safety check tripped on purpose, for example a runtime error in Swift or Rust code. It is an app bug, not a hardware fault.".into()
    } else if t.contains("CRASH") || s.contains("SIGABRT") {
        "The app stopped itself after detecting an internal error (a failed assertion or an unhandled exception).".into()
    } else if t.contains("RESOURCE") {
        "The app used more processor time, memory or disk writing than the system allows for a process.".into()
    } else if t.contains("GUARD") {
        "The app misused a protected resource (a file or system handle), so the system stopped it.".into()
    } else if t.contains("ARITHMETIC") {
        "The app attempted an invalid calculation, such as dividing by zero.".into()
    } else {
        format!("The system ended the app after the exception {} ({}).", ty, sig)
    }
}

fn explain_termination(namespace: &str, indicator: &str) -> Option<String> {
    let n = namespace.to_uppercase();
    Some(match n.as_str() {
        "DYLD" => "A required library could not be loaded (a missing or incompatible component).".into(),
        "CODESIGNING" => "The app's digital signature was invalid, so the system refused to run it.".into(),
        "WATCHDOG" => "The app stopped responding for too long and the system terminated it.".into(),
        "TCC" => "The app used something protected (camera, files, microphone) without permission.".into(), // a reason macOS reports; kept so old reports still read
        "JETSAM" => "The system ended the app to free memory.".into(),
        _ => {
            if indicator.is_empty() {
                return None;
            }
            format!("Termination reason: {} {}", namespace, indicator)
        }
    })
}

fn explain_panic(s: &str) -> (String, String) {
    let l = s.to_lowercase();
    if let Some(i) = l.find("no successful checkins from ") {
        let rest = &s[i + "no successful checkins from ".len()..];
        let who: String = rest.split(|c: char| c.is_whitespace() || c == ',' || c == '(').next().unwrap_or("a system process").to_string();
        return (format!("A system process ({}) stopped responding", who), format!("The system restarted because a critical background process, {}, froze and the system watchdog could not recover it.", who));
    }
    if l.contains("watchdog timeout") {
        return ("Watchdog timeout".into(), "A critical part of the system stopped responding, so the watchdog forced a restart.".into());
    }
    if l.contains("thermal") || l.contains("overtemp") || l.contains("temperature") {
        return ("Overheating".into(), "The computer shut itself down to protect the hardware from overheating.".into());
    }
    if l.contains("kernel data abort") || l.contains("kernel instruction fetch abort") || l.contains("kernel trap") {
        return ("Kernel fault".into(), "The core of the system hit an invalid memory access. Usually caused by a faulty driver or, more rarely, failing hardware.".into());
    }
    if l.contains("smc") || l.contains("power") {
        return ("Power-related fault".into(), "A power or battery controller reported a problem that forced a restart.".into());
    }
    if l.contains("memory") || l.contains("zalloc") || l.contains("out of") {
        return ("Memory fault".into(), "The kernel ran into a memory problem. Failing RAM or a driver bug can cause this.".into());
    }
    ("Kernel panic".into(), "The whole system restarted after an unrecoverable error. The technical panic string is in the details.".into())
}

fn parse_ips(path: &Path, name: &str, epoch: u64) -> Option<CrashReport> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 6_000_000 {
        return None;
    }
    let txt = std::fs::read_to_string(path).ok()?;
    let (head_line, body) = txt.split_once('\n').unwrap_or((&txt, ""));
    let head: serde_json::Value = serde_json::from_str(head_line).unwrap_or(serde_json::Value::Null);
    let body_json: serde_json::Value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
    let app = head.get("app_name").and_then(|x| x.as_str()).unwrap_or(name.split(['-', '_']).next().unwrap_or(name)).to_string();
    let when = head.get("timestamp").and_then(|x| x.as_str()).map(|s| s.split('.').next().unwrap_or(s).to_string()).unwrap_or_else(|| stamp(epoch));
    let os = head.get("os_version").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let bug = head.get("bug_type").and_then(|x| x.as_str()).unwrap_or("");
    let mut details = Vec::new();
    kv(&mut details, "Process", &app);
    kv(&mut details, "OS", &os);
    kv(&mut details, "Report type", bug);

    if name.starts_with("JetsamEvent") || bug == "298" {
        // memory kill
        let page = body_json.get("pageSize").and_then(|x| x.as_u64()).unwrap_or(16384);
        let mut procs: Vec<(String, u64, String)> = Vec::new();
        if let Some(a) = body_json.get("processes").and_then(|x| x.as_array()) {
            for p in a {
                let n = p.get("name").and_then(|x| x.as_str()).unwrap_or("?").to_string();
                let rp = p.get("rpages").and_then(|x| x.as_u64()).unwrap_or(0);
                let why = p.get("reason").and_then(|x| x.as_str()).unwrap_or("").to_string();
                procs.push((n, rp * page, why));
            }
        }
        procs.sort_by_key(|p| std::cmp::Reverse(p.1));
        let killed: Vec<&(String, u64, String)> = procs.iter().filter(|p| !p.2.is_empty()).collect();
        let big = procs.first().cloned().unwrap_or(("?".into(), 0, String::new()));
        let largest = body_json.get("largestProcess").and_then(|x| x.as_str()).unwrap_or(&big.0).to_string();
        kv(&mut details, "Biggest memory user", format!("{} ({})", largest, crate::level::bytes(big.1)));
        for (n, sz, why) in killed.iter().take(4) {
            kv(&mut details, "Terminated", format!("{} ({}) - {}", n, crate::level::bytes(*sz), why));
        }
        return Some(CrashReport {
            when,
            epoch,
            kind: CrashKind::Jetsam,
            process: if let Some((n, _, _)) = killed.first() { (*n).clone() } else { largest.clone() },
            headline: "The system ran out of memory and closed apps".into(),
            plain: format!("Memory ran short, so the system force-quit apps to protect the system. The biggest memory user at that moment was {}. Closing heavy apps or adding memory prevents this.", largest),
            details,
            path: path.to_string_lossy().into(),
        });
    }
    if name.starts_with("Kernel") || bug == "210" || name.ends_with(".panic") {
        let ps = body_json
            .get("panicString")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .or_else(|| txt.lines().find(|l| l.contains("panic(")).map(|s| s.to_string()))
            .unwrap_or_default();
        let first: String = ps.lines().next().unwrap_or("").chars().take(300).collect();
        let (head, plain) = explain_panic(&ps);
        kv(&mut details, "Panic string", first);
        if let Some(kext) = ps.lines().find(|l| l.contains("Kernel Extensions in backtrace")) {
            kv(&mut details, "Drivers involved", kext.to_string());
        }
        return Some(CrashReport { when, epoch, kind: CrashKind::KernelPanic, process: "The system kernel".into(), headline: head, plain, details, path: path.to_string_lossy().into() });
    }
    // regular app crash / user fault
    let ex = body_json.get("exception");
    let ty = ex.and_then(|e| e.get("type")).and_then(|x| x.as_str()).unwrap_or("");
    let sig = ex.and_then(|e| e.get("signal")).and_then(|x| x.as_str()).unwrap_or("");
    let codes = ex.and_then(|e| e.get("codes")).and_then(|x| x.as_str()).unwrap_or("");
    let term = body_json.get("termination");
    let tns = term.and_then(|t| t.get("namespace")).and_then(|x| x.as_str()).unwrap_or("");
    let tind = term.and_then(|t| t.get("indicator")).and_then(|x| x.as_str()).unwrap_or("");
    let asi = body_json.get("asi").map(|a| a.to_string()).unwrap_or_default();
    kv(&mut details, "Exception", format!("{} {}", ty, sig).trim().to_string());
    kv(&mut details, "Codes", codes);
    kv(&mut details, "Termination", format!("{} {}", tns, tind).trim().to_string());
    if !asi.is_empty() && asi != "null" {
        kv(&mut details, "App info", asi.chars().take(240).collect::<String>());
    }
    let mut plain = if ty.is_empty() && tns.is_empty() { "The app stopped unexpectedly. The report holds technical details.".to_string() } else { explain_exception(ty, sig) };
    if let Some(t) = explain_termination(tns, tind) {
        plain = format!("{} {}", plain, t);
    }
    let kind = if name.starts_with("ExcUserFault") { CrashKind::UserFault } else { CrashKind::AppCrash };
    Some(CrashReport {
        when,
        epoch,
        kind,
        process: app.clone(),
        headline: if kind == CrashKind::UserFault { format!("{} hit a recoverable fault", app) } else { format!("{} crashed", app) },
        plain,
        details,
        path: path.to_string_lossy().into(),
    })
}

fn parse_diag(path: &Path, name: &str, epoch: u64) -> Option<CrashReport> {
    let txt = std::fs::read_to_string(path).ok()?;
    let head: String = txt.lines().take(60).collect::<Vec<_>>().join("\n");
    let get = |k: &str| -> String { head.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string())).unwrap_or_default() };
    let command = get("Command:");
    let process = if command.is_empty() { name.split('_').next().unwrap_or(name).to_string() } else { command };
    let mut details = Vec::new();
    kv(&mut details, "Process", &process);
    kv(&mut details, "Event", get("Event:"));
    kv(&mut details, "Action taken", get("Action taken:"));
    kv(&mut details, "Path", get("Path:"));
    let cpu = get("CPU:");
    let writes = get("Writes:");
    kv(&mut details, "CPU", &cpu);
    kv(&mut details, "Writes", &writes);
    kv(&mut details, "Duration", get("Duration:"));
    let (kind, headline, plain) = if name.contains("cpu_resource") {
        (CrashKind::CpuResource, format!("{} used the processor heavily", process), format!("{} used far more processor time than the system normally allows for a background program. {} Nothing was terminated; the system only logged it.", process, if cpu.is_empty() { String::new() } else { format!("({})", cpu) }))
    } else if name.contains("disk_writes") {
        (CrashKind::DiskWrites, format!("{} wrote a lot to the drive", process), format!("{} wrote an unusually large amount of data to the drive in a short time, which wears an SSD. {}", process, writes))
    } else if name.contains("spin") || name.contains("hang") {
        (CrashKind::Hang, format!("{} stopped responding", process), format!("{} was not responding (the 'spinning beach ball'). This report shows what it was doing.", process))
    } else {
        (CrashKind::Other, format!("Diagnostic note about {}", process), "The system logged an unusual event for this program. The details are below.".to_string())
    };
    Some(CrashReport { when: stamp(epoch), epoch, kind, process, headline, plain, details, path: path.to_string_lossy().into() })
}

/// Newest-first list of reports from the last 30 days.
pub fn scan_reports() -> Vec<CrashReport> {
    if cfg!(target_os = "linux") {
        return crate::linux::crashes();
    }
    let cutoff = epoch_now().saturating_sub(30 * 86400);
    let mut files: Vec<(PathBuf, u64)> = Vec::new();
    for d in report_dirs() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ep = file_epoch(&p);
            if ep >= cutoff {
                files.push((p, ep));
            }
        }
    }
    files.sort_by_key(|(_, e)| std::cmp::Reverse(*e));
    files.truncate(80);
    let mut out = Vec::new();
    for (p, ep) in files {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        let r = match ext {
            "ips" | "panic" | "crash" => parse_ips(&p, &name, ep),
            "diag" | "spin" | "hang" => parse_diag(&p, &name, ep),
            _ => None,
        };
        if let Some(r) = r {
            out.push(r);
        }
    }
    out
}

fn shutdown_plain(code: i32) -> String {
    match code {
        5 => "The last shutdown was normal (you chose Shut Down or Restart).".into(),
        3 => "The last shutdown was forced: the power button was held down, or the computer froze and was force-restarted.".into(),
        0 => "The last shutdown was an unexpected loss of power (the battery ran flat or power was cut).".into(),
        -60 => "The last shutdown ended abnormally (startup disk problem).".into(),
        -61 => "The last shutdown was caused by a process that stopped responding (watchdog).".into(),
        -62 | -63 => "The last shutdown was caused by the system detecting a serious fault.".into(),
        -71 => "The last shutdown was linked to a memory (RAM) problem.".into(),
        -74 => "The last shutdown was linked to the battery or power system.".into(),
        -95 => "The last shutdown was caused by the processor getting too hot.".into(),
        -128 => "The last shutdown was an unexplained crash (a kernel panic or hard crash).".into(),
        c if c < 0 => format!("The last shutdown ended abnormally (cause code {}). Check the kernel panic report if one exists.", c),
        c => format!("The last shutdown reported cause code {}.", c),
    }
}

/// Reads macOS's "Previous shutdown cause" message from the first minutes after boot.
/// Only possible while those log lines still exist (recent boots).
pub fn read_shutdown(uptime: u64, boot_time: u64) -> ShutdownInfo {
    if cfg!(target_os = "linux") {
        return crate::linux::shutdown();
    }
    if !cfg!(target_os = "macos") || boot_time == 0 {
        return ShutdownInfo { code: None, plain: "Shutdown cause is only available on this system.".into(), checked: true };
    }
    if uptime > 6 * 86400 {
        return ShutdownInfo { code: None, plain: "This computer was last restarted too long ago for the system log to still hold the shutdown cause.".into(), checked: true };
    }
    let fmt = |t: u64| -> String { Command::new("date").args(["-r", &t.to_string(), "+%Y-%m-%d %H:%M:%S"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default() };
    let (a, b) = (fmt(boot_time.saturating_sub(120)), fmt(boot_time + 900));
    let out = Command::new("/usr/bin/log")
        .args(["show", "--start", &a, "--end", &b, "--style", "compact", "--predicate", "eventMessage CONTAINS \"Previous shutdown cause\""])
        .output();
    if let Ok(o) = out {
        let txt = String::from_utf8_lossy(&o.stdout);
        for l in txt.lines() {
            if let Some(i) = l.find("Previous shutdown cause:") {
                let code: Option<i32> = l[i + 24..].trim().split_whitespace().next().and_then(|x| x.trim_matches(|c: char| !c.is_ascii_digit() && c != '-').parse().ok());
                if let Some(c) = code {
                    return ShutdownInfo { code: Some(c), plain: shutdown_plain(c), checked: true };
                }
            }
        }
    }
    ShutdownInfo { code: None, plain: "The system log did not record a shutdown cause for the last restart.".into(), checked: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_common_crashes() {
        assert!(explain_exception("EXC_BAD_ACCESS", "SIGSEGV").contains("memory"));
        assert!(explain_exception("EXC_CRASH", "SIGABRT").contains("stopped itself"));
        let (h, p) = explain_panic("panic(cpu 4): userspace watchdog timeout: no successful checkins from WindowServer in 120 seconds");
        assert!(h.contains("WindowServer") && p.contains("froze"));
        assert!(shutdown_plain(5).contains("normal"));
        assert!(shutdown_plain(3).contains("forced"));
    }

    #[test]
    fn parses_an_app_crash_report() {
        let dir = std::env::temp_dir().join(format!("tasklens-ips-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Demo-2026-01-01-000000.ips");
        std::fs::write(&f, "{\"app_name\":\"Demo\",\"timestamp\":\"2026-01-01 00:00:00.00 +0000\",\"bug_type\":\"309\",\"os_version\":\"The system 27\"}\n{\"exception\":{\"type\":\"EXC_BAD_ACCESS\",\"signal\":\"SIGSEGV\"},\"termination\":{\"namespace\":\"SIGNAL\",\"indicator\":\"Segmentation fault: 11\"}}").unwrap();
        let r = parse_ips(&f, "Demo-2026-01-01-000000.ips", 0).expect("parses");
        assert_eq!(r.kind, CrashKind::AppCrash);
        assert!(r.headline.contains("Demo crashed"));
        assert!(r.plain.contains("memory"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
