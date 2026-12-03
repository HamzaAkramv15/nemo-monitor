//! Linux data sources. The macOS originals (vm_stat, pmset, diskutil, launchd, DiagnosticReports) have no counterpart here, so each reading
//! comes from /proc, /sys or the standard tools of a systemd desktop (ss, lsblk, systemctl, coredumpctl, journalctl). Every parser is a pure
//! function over text so that it is tested without the tools; a missing tool simply yields an empty answer, never an error.

use std::collections::HashMap;
use std::process::Command;

use crate::data::{Battery, Conn, CrashKind, CrashReport, DriveHealth, Hardware, StartupItem, VmStat};

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

fn kb(text: &str, key: &str) -> u64 {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')).and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

// ── memory ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// /proc/meminfo + /proc/vmstat → the counters the screens know (in 4 KiB pages). "Wired" is the kernel's own unreclaimable memory,
/// "compressed" is zswap's pool when there is one
pub fn parse_vm(meminfo: &str, vmstat: &str) -> VmStat {
    let pages = |k: &str| kb(meminfo, k) / 4;
    let swap = |k: &str| vmstat.lines().find_map(|l| l.strip_prefix(k)?.trim().parse().ok()).unwrap_or(0);
    VmStat {
        page_size: 4096,
        free: pages("MemFree"),
        active: pages("Active"),
        inactive: pages("Inactive"),
        wired: pages("SUnreclaim") + pages("KernelStack") + pages("PageTables") + pages("Unevictable"),
        compressed: pages("Zswapped"),
        speculative: 0,
        file_backed: pages("Cached"),
        anonymous: pages("AnonPages"),
        swapins: swap("pswpin "),
        swapouts: swap("pswpout "),
    }
}

pub fn vm_stat() -> Option<VmStat> {
    let m = read("/proc/meminfo");
    (!m.is_empty()).then(|| parse_vm(&m, &read("/proc/vmstat")))
}

// ── processor ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// how much of its top speed the processor is allowed (%): the policy cap against the hardware maximum; below 100 it is power-saver, a thermal limit or a user cap
pub fn speed_limit_pct(scaling_max: u64, hw_max: u64) -> Option<u32> {
    (hw_max > 0 && scaling_max > 0).then(|| ((scaling_max * 100) / hw_max).min(100) as u32)
}

pub fn speed_limit() -> Option<u32> {
    let n = |p: &str| read(p).trim().parse::<u64>().unwrap_or(0);
    speed_limit_pct(n("/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq"), n("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq"))
}

pub fn hardware(h: &mut Hardware) {
    h.model_name = read("/sys/devices/virtual/dmi/id/product_name").trim().to_string();
    h.model_id = read("/sys/devices/virtual/dmi/id/product_version").trim().to_string();
    h.chip = read("/proc/cpuinfo").lines().find_map(|l| l.strip_prefix("model name")?.split_once(':').map(|x| x.1.trim().to_string())).unwrap_or_default();
    let total = kb(&read("/proc/meminfo"), "MemTotal");
    if total > 0 {
        h.memory = format!("{:.0} GB", total as f64 / 1024.0 / 1024.0);
    }
}

/// threads per process (`ps -eo pid=,nlwp=`)
pub fn thread_counts() -> HashMap<u32, u32> {
    let mut m = HashMap::new();
    for l in run("ps", &["-eo", "pid=,nlwp="]).unwrap_or_default().lines() {
        let mut it = l.split_whitespace();
        if let (Some(Ok(p)), Some(Ok(n))) = (it.next().map(|x| x.parse::<u32>()), it.next().map(|x| x.parse::<u32>())) {
            m.insert(p, n);
        }
    }
    m
}

// ── battery ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// full capacity now against the design capacity (%); None when the battery does not say
pub fn battery_wear(full: u64, design: u64) -> Option<u32> {
    (design > 0 && full > 0).then(|| ((full * 100) / design).min(100) as u32)
}

pub fn battery_health(b: &mut Battery) {
    let base = "/sys/class/power_supply/BAT0";
    let n = |f: &str| read(&format!("{base}/{f}")).trim().parse::<u64>().unwrap_or(0);
    b.cycles = Some(n("cycle_count") as u32).filter(|c| *c > 0);
    let (full, design) = (n("energy_full").max(n("charge_full")), n("energy_full_design").max(n("charge_full_design")));
    if let Some(p) = battery_wear(full, design) {
        b.max_capacity = format!("{p}%");
        b.condition = if p >= 80 { "Normal".into() } else { "Service soon".into() };
    }
}

// ── drives ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `lsblk -J -b -o NAME,MODEL,TRAN,ROTA,SIZE,TYPE,PKNAME` → the physical disk that holds `root_source` (a device such as /dev/nvme0n1p2)
pub fn parse_lsblk(json: &str, root_source: &str) -> Option<DriveHealth> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let devs = v.get("blockdevices")?.as_array()?;
    // `findmnt` names a btrfs subvolume root like /dev/nvme0n1p7[/root]: the device is what comes before the bracket
    let want = root_source.split('[').next().unwrap_or(root_source).rsplit('/').next().unwrap_or(root_source);
    // the disk is the top-level device that is, or contains, the root device
    fn has(d: &serde_json::Value, want: &str) -> bool {
        d.get("name").and_then(|x| x.as_str()) == Some(want) || d.get("children").and_then(|c| c.as_array()).is_some_and(|c| c.iter().any(|x| has(x, want)))
    }
    let d = devs.iter().find(|d| has(d, want))?;
    let s = |k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let rota = d.get("rota").map(|x| x.as_bool().unwrap_or_else(|| x.as_str() == Some("1") || x.as_u64() == Some(1)));
    let tran = s("tran");
    Some(DriveHealth {
        device: format!("/dev/{}", s("name")),
        media_name: s("model"),
        smart: String::new(),
        solid_state: rota.map(|r| !r),
        internal: Some(tran != "usb"),
        protocol: tran.to_uppercase(),
        size: d.get("size").and_then(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0),
    })
}

pub fn drives() -> Vec<DriveHealth> {
    let src = run("findmnt", &["-no", "SOURCE", "/"]).unwrap_or_default();
    let Some(json) = run("lsblk", &["-J", "-b", "-o", "NAME,MODEL,TRAN,ROTA,SIZE,TYPE"]) else { return vec![] };
    let Some(mut d) = parse_lsblk(&json, src.trim()) else { return vec![] };
    // SMART needs root or a group with access; when smartctl may read the disk it answers, otherwise the field stays empty ("n/a" on screen)
    if let Some(out) = run("smartctl", &["-H", &d.device]) {
        d.smart = if out.contains("PASSED") { "Verified".into() } else if out.contains("FAILED") { "Failing".into() } else { String::new() };
    }
    vec![d]
}

// ── connections ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// `ss -H -tunap`: Netid State Recv-Q Send-Q Local Peer Process
pub fn parse_ss(text: &str) -> Vec<Conn> {
    let mut out = vec![];
    for l in text.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 6 {
            continue;
        }
        let (proto, state, local, remote) = (f[0].to_uppercase(), f[1], f[4], f[5]);
        // users:(("firefox",pid=1234,fd=55))
        let tail = f.get(6).copied().unwrap_or("");
        let process = tail.split("((\"").nth(1).and_then(|x| x.split('"').next()).unwrap_or("").to_string();
        let pid = tail.split("pid=").nth(1).and_then(|x| x.split(|c: char| !c.is_ascii_digit()).next()).and_then(|x| x.parse().ok()).unwrap_or(0);
        out.push(Conn {
            pid,
            process,
            proto,
            local: local.to_string(),
            remote: if remote == "*:*" || remote.ends_with(":*") { String::new() } else { remote.to_string() },
            state: match state {
                "ESTAB" => "ESTABLISHED".into(),
                "UNCONN" | "LISTEN" => "LISTEN".into(),
                other => other.to_string(),
            },
        });
    }
    out
}

pub fn connections() -> Vec<Conn> {
    parse_ss(&run("ss", &["-H", "-tunap"]).unwrap_or_default())
}

// ── startup ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn desktop_field(text: &str, key: &str) -> String {
    let mut in_entry = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
        } else if in_entry {
            if let Some(v) = l.strip_prefix(key).and_then(|r| r.strip_prefix('=')) {
                return v.trim().to_string();
            }
        }
    }
    String::new()
}

/// one autostart `.desktop` file → an item (hidden or switched off ones count as disabled)
pub fn parse_autostart(file: &str, text: &str, scope: &str) -> StartupItem {
    let name = desktop_field(text, "Name");
    StartupItem {
        label: if name.is_empty() { file.trim_end_matches(".desktop").to_string() } else { name },
        program: desktop_field(text, "Exec"),
        path: file.to_string(),
        scope: scope.to_string(),
        run_at_load: true,
        keep_alive: false,
        disabled: desktop_field(text, "Hidden") == "true" || desktop_field(text, "X-GNOME-Autostart-enabled") == "false",
        running_pid: None,
        last_exit: None,
        user_added: scope.starts_with("Your"),
    }
}

/// what an item is for a person: an app that starts with their login, a service they (or an administrator) added, or something the system itself runs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartKind {
    App,
    Service,
    System,
}

pub fn start_kind(it: &StartupItem) -> StartKind {
    if it.scope.contains("autostart") {
        if it.user_added { StartKind::App } else { StartKind::System }
    } else if it.user_added {
        StartKind::Service
    } else {
        StartKind::System
    }
}

/// `systemctl show -p Id,FragmentPath` blocks → unit → where its file lives
pub fn parse_fragments(text: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for block in text.split("\n\n") {
        let (mut id, mut path) = (String::new(), String::new());
        for l in block.lines() {
            if let Some(v) = l.strip_prefix("Id=") {
                id = v.to_string();
            } else if let Some(v) = l.strip_prefix("FragmentPath=") {
                path = v.to_string();
            }
        }
        if !id.is_empty() {
            m.insert(id, path);
        }
    }
    m
}

/// a unit file the person or an administrator made lives under the home folder's config or /etc; the system's own live under /usr or /lib
pub fn unit_is_user_added(path: &str, home: &str) -> bool {
    (!home.is_empty() && path.starts_with(&format!("{home}/.config/"))) || path.starts_with("/etc/systemd/")
}

/// `systemctl list-units --type=service --state=running` style rows → (unit, active)
pub fn parse_units(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.split_whitespace().next()).filter(|n| n.ends_with(".service")).map(|n| n.to_string()).collect()
}

/// `systemctl show --type=service -p Id,MainPID,ActiveState` → unit → main pid of the units that are running
pub fn parse_running(text: &str) -> HashMap<String, u32> {
    let mut m = HashMap::new();
    for block in text.split("\n\n") {
        let (mut id, mut pid, mut active) = (String::new(), 0u32, false);
        for l in block.lines() {
            if let Some(v) = l.strip_prefix("Id=") {
                id = v.to_string();
            } else if let Some(v) = l.strip_prefix("MainPID=") {
                pid = v.parse().unwrap_or(0);
            } else if l == "ActiveState=active" {
                active = true;
            }
        }
        if active && !id.is_empty() {
            m.insert(id, pid);
        }
    }
    m
}

/// a service that is in the failed state, with why (as far as systemd says) and since when
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FailedUnit {
    /// the unit name as systemd writes it (`app-picom@autostart.service`)
    pub unit: String,
    /// a name a person can read
    pub title: String,
    pub description: String,
    /// "your own services" (the user manager) or "the computer's" (the system manager)
    pub user: bool,
    /// `exit-code`, `signal`, `timeout`, `core-dump`, `start-limit-hit`…
    pub result: String,
    pub exit_status: Option<i32>,
    pub since: String,
}

/// `systemctl list-units --failed --plain --no-legend` → unit and description of each failed unit (the unit name may contain `\x2d` escapes)
pub fn parse_failed_list(text: &str, user: bool) -> Vec<FailedUnit> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim_start_matches(|c: char| c == '●' || c == '*' || c == ' ');
            let mut it = l.split_whitespace();
            let unit = it.next()?.to_string();
            if !unit.contains('.') {
                return None;
            }
            // LOAD ACTIVE SUB DESCRIPTION…
            let (_load, active, _sub) = (it.next()?, it.next()?, it.next()?);
            if active != "failed" {
                return None;
            }
            let description = it.collect::<Vec<_>>().join(" ");
            let title = crate::identity::unescape_unit(unit.trim_end_matches(".service").trim_start_matches("app-").trim_end_matches("@autostart"));
            Some(FailedUnit { title: if description.is_empty() { title } else { description.clone() }, unit, description, user, ..Default::default() })
        })
        .collect()
}

/// `systemctl show -p Result,ExecMainStatus,InactiveEnterTimestamp` for one unit
pub fn parse_unit_show(text: &str, u: &mut FailedUnit) {
    for l in text.lines() {
        if let Some(v) = l.strip_prefix("Result=") {
            u.result = v.to_string();
        } else if let Some(v) = l.strip_prefix("ExecMainStatus=") {
            u.exit_status = v.parse().ok();
        } else if let Some(v) = l.strip_prefix("InactiveEnterTimestamp=") {
            u.since = v.to_string();
        }
    }
}

/// what a failure means, in a sentence
pub fn explain_failure(u: &FailedUnit) -> String {
    let what = match u.result.as_str() {
        "exit-code" => match u.exit_status {
            Some(c) => format!("It started and then stopped with an error (exit code {c})."),
            None => "It started and then stopped with an error.".to_string(),
        },
        "signal" | "core-dump" => "It crashed.".to_string(),
        "timeout" => "It did not start or stop in time.".to_string(),
        "start-limit-hit" => "It failed so often in a row that systemd stopped trying.".to_string(),
        "resources" => "The system could not give it what it needed to start.".to_string(),
        "" => "systemd says it failed, and gives no reason.".to_string(),
        other => format!("It failed ({other})."),
    };
    format!("{what} {}", if u.user { "It is one of your own services: nothing else depends on it staying down, and it will not be started again by itself." } else { "It is one of the computer's own services." })
}

pub fn run_with_timeout(cmd: &str, args: &[&str], secs: u64) -> Option<String> {
    let mut ch = std::process::Command::new(cmd).args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).spawn().ok()?;
    let t0 = std::time::Instant::now();
    loop {
        match ch.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed().as_secs() >= secs => {
                let _ = ch.kill();
                let _ = ch.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(_) => return None,
        }
    }
    use std::io::Read;
    let mut s = String::new();
    ch.stdout.take()?.read_to_string(&mut s).ok()?;
    Some(s)
}

/// a fixed list for tests of the screen (`NEMO_MONITOR_FAKE_FAILED=1`): never used otherwise
pub fn fake_failed() -> Vec<FailedUnit> {
    vec![
        FailedUnit { unit: "app-demo\\x2dsync@autostart.service".into(), title: "Demo Sync".into(), description: "Demo Sync".into(), user: true, result: "exit-code".into(), exit_status: Some(1), since: "Tue 2026-12-01 09:02:22".into() },
        FailedUnit { unit: "demo-printer.service".into(), title: "Demo printer helper".into(), description: "Demo printer helper".into(), user: false, result: "timeout".into(), exit_status: None, since: "Tue 2026-12-01 08:58:10".into() },
    ]
}

/// every failed service of the user's manager and of the system's
pub fn failed_units() -> Vec<FailedUnit> {
    let mut out = vec![];
    for user in [true, false] {
        let mut args: Vec<&str> = if user { vec!["--user"] } else { vec![] };
        args.extend(["list-units", "--failed", "--plain", "--no-legend", "--no-pager", "--type=service"]);
        let Some(t) = run_with_timeout("systemctl", &args, 5) else { continue };
        for mut u in parse_failed_list(&t, user) {
            let mut a: Vec<&str> = if user { vec!["--user"] } else { vec![] };
            a.extend(["show", &u.unit, "-p", "Result,ExecMainStatus,InactiveEnterTimestamp"]);
            if let Some(s) = run_with_timeout("systemctl", &a, 3) {
                parse_unit_show(&s, &mut u);
            }
            out.push(u);
        }
    }
    out
}

/// the last lines the journal has for a unit (what it said as it failed), on demand
pub fn unit_journal(unit: &str, user: bool) -> Option<String> {
    if !crate::startctl::valid_unit_name(unit) {
        return None;
    }
    let mut a: Vec<&str> = if user { vec!["--user"] } else { vec![] };
    a.extend(["-u", unit, "-n", "8", "--no-pager", "-o", "cat"]);
    run_with_timeout("journalctl", &a, 5).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

pub fn startup() -> Vec<StartupItem> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut items = vec![];
    for (dir, scope) in [(format!("{home}/.config/autostart"), "Your login (autostart entry)"), ("/etc/xdg/autostart".to_string(), "Every user login (autostart entry)")] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        files.sort();
        for p in files {
            if let Ok(t) = std::fs::read_to_string(&p) {
                items.push(parse_autostart(&p.display().to_string(), &t, scope));
            }
        }
    }
    // user services (enabled) and system services (enabled), with what is running right now
    let user_run = parse_running(&run("systemctl", &["--user", "show", "--type=service", "-p", "Id,MainPID,ActiveState"]).unwrap_or_default());
    let sys_run = parse_running(&run("systemctl", &["show", "--type=service", "-p", "Id,MainPID,ActiveState"]).unwrap_or_default());
    let user_frag = parse_fragments(&run("systemctl", &["--user", "show", "--type=service", "-p", "Id,FragmentPath"]).unwrap_or_default());
    let sys_frag = parse_fragments(&run("systemctl", &["show", "--type=service", "-p", "Id,FragmentPath"]).unwrap_or_default());
    for (args, scope) in [(vec!["--user"], "Your login (user service)"), (vec![], "Computer start (system service)")] {
        let mut a = args.clone();
        a.extend(["list-unit-files", "--type=service", "--state=enabled", "--no-legend", "--no-pager"]);
        for name in run("systemctl", &a).unwrap_or_default().lines().filter_map(|l| l.split_whitespace().next()).filter(|n| n.ends_with(".service")) {
            items.push(StartupItem {
                label: name.to_string(),
                program: String::new(),
                path: name.to_string(),
                scope: scope.to_string(),
                run_at_load: true,
                keep_alive: false,
                disabled: false,
                running_pid: None,
                last_exit: None,
                user_added: false,
            });
            if let Some(it) = items.last_mut() {
                let frag = if scope.starts_with("Your") { &user_frag } else { &sys_frag };
                it.user_added = frag.get(&it.label).map(|p| unit_is_user_added(p, &home)).unwrap_or(false);
                let table = if scope.starts_with("Your") { &user_run } else { &sys_run };
                it.running_pid = table.get(&it.label).copied().map(|p| p.max(1));
            }
        }
    }
    items
}

// ── crash history ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn signal_name(n: i64) -> &'static str {
    match n {
        4 => "SIGILL",
        6 => "SIGABRT",
        7 => "SIGBUS",
        8 => "SIGFPE",
        11 => "SIGSEGV",
        _ => "a signal",
    }
}

fn explain_signal(n: i64) -> &'static str {
    match n {
        11 | 7 => "The program touched memory it does not own. That is a bug in the program (or in one of its libraries).",
        6 => "The program stopped itself after it found an internal error (a failed check or an unhandled exception).",
        4 => "The program ran an instruction the processor cannot execute, usually a built-in safety check or a build for another processor.",
        8 => "The program divided by zero or did another impossible calculation.",
        _ => "The program was ended by a signal it did not handle.",
    }
}

/// `coredumpctl --json=short list` → crash reports
pub fn parse_coredumps(json: &str) -> Vec<CrashReport> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return vec![] };
    let Some(list) = v.as_array() else { return vec![] };
    list.iter()
        .filter_map(|e| {
            let epoch = e.get("time").and_then(|x| x.as_u64()).map(|us| us / 1_000_000)?;
            let exe = e.get("exe").and_then(|x| x.as_str()).unwrap_or("");
            let name = exe.rsplit('/').next().filter(|s| !s.is_empty()).or_else(|| e.get("comm").and_then(|x| x.as_str())).unwrap_or("a program").to_string();
            let sig = e.get("sig").and_then(|x| x.as_i64()).unwrap_or(0);
            let pid = e.get("pid").and_then(|x| x.as_u64()).unwrap_or(0);
            let mut details = vec![("Signal".to_string(), format!("{} ({sig})", signal_name(sig))), ("Process ID".to_string(), pid.to_string())];
            if !exe.is_empty() {
                details.push(("Program".to_string(), exe.to_string()));
            }
            Some(CrashReport {
                when: crate::history::stamp(epoch),
                epoch,
                kind: CrashKind::AppCrash,
                headline: format!("{name} crashed ({})", signal_name(sig)),
                plain: explain_signal(sig).to_string(),
                process: name,
                details,
                path: format!("coredumpctl info {pid}"),
            })
        })
        .collect()
}

/// kernel journal lines "Out of memory: Killed process 1234 (name) …" → memory-kill reports; the journal prefix carries the time as a unix stamp with `-o short-unix`
pub fn parse_oom(text: &str) -> Vec<CrashReport> {
    let mut out = vec![];
    for l in text.lines() {
        let Some(rest) = l.split("Out of memory: Killed process ").nth(1) else { continue };
        let epoch = l.split_whitespace().next().and_then(|t| t.split('.').next()).and_then(|t| t.parse::<u64>().ok()).unwrap_or(0);
        let pid = rest.split_whitespace().next().unwrap_or("").to_string();
        let name = rest.split('(').nth(1).and_then(|x| x.split(')').next()).unwrap_or("a program").to_string();
        let rss = rest.split("anon-rss:").nth(1).and_then(|x| x.split("kB").next()).and_then(|x| x.trim().parse::<u64>().ok()).unwrap_or(0);
        out.push(CrashReport {
            when: crate::history::stamp(epoch),
            epoch,
            kind: CrashKind::Jetsam,
            headline: format!("{name} was closed because memory ran out"),
            plain: "The computer ran out of memory, so the system ended the biggest program to keep running. Closing other programs or adding swap helps.".into(),
            process: name,
            details: vec![("Process ID".to_string(), pid), ("Memory it held".to_string(), format!("{:.0} MB", rss as f64 / 1024.0))],
            path: "journalctl -k".into(),
        });
    }
    out
}

pub fn crashes() -> Vec<CrashReport> {
    let mut v = parse_coredumps(&run("coredumpctl", &["--json=short", "--no-pager", "list"]).unwrap_or_default());
    v.extend(parse_oom(&run("journalctl", &["-k", "--no-pager", "-o", "short-unix", "--since", "-14d", "-g", "Out of memory: Killed process"]).unwrap_or_default()));
    v.sort_by_key(|r| std::cmp::Reverse(r.epoch));
    v.truncate(80);
    v
}

/// the end of the previous boot's journal: a clean power-off or reboot leaves systemd's shutdown lines, a crash or a pulled plug leaves none
pub fn parse_shutdown(last_lines: &str, had_previous_boot: bool) -> crate::data::ShutdownInfo {
    use crate::data::ShutdownInfo;
    if !had_previous_boot {
        return ShutdownInfo { code: None, plain: "The system log holds only this start, so the cause of the last shutdown is not known.".into(), checked: true };
    }
    let clean = ["Reached target Power-Off", "Reached target System Reboot", "Reached target Reboot", "systemd-shutdown", "Shutting down."].iter().any(|k| last_lines.contains(k));
    if clean {
        ShutdownInfo { code: Some(5), plain: "The last shutdown was normal: the system was told to power off or restart and closed everything first.".into(), checked: true }
    } else {
        ShutdownInfo { code: Some(-1), plain: "The last session ended without the normal shutdown steps: a power cut, a crash or a forced power-off.".into(), checked: true }
    }
}

pub fn shutdown() -> crate::data::ShutdownInfo {
    let boots = run("journalctl", &["--list-boots", "--no-pager"]).unwrap_or_default().lines().filter(|l| !l.trim().is_empty()).count();
    let tail = if boots > 1 { run("journalctl", &["-b", "-1", "-n", "40", "-o", "cat", "--no-pager"]).unwrap_or_default() } else { String::new() };
    parse_shutdown(&tail, boots > 1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_normal_shutdown_and_a_crash_are_told_apart() {
        let clean = super::parse_shutdown("Stopped target Basic System.\nReached target Power-Off.\n", true);
        assert_eq!(clean.code, Some(5));
        let crash = super::parse_shutdown("pipewire: connected\nkernel: usb 1-2: new device\n", true);
        assert_eq!(crash.code, Some(-1));
        let first = super::parse_shutdown("", false);
        assert_eq!(first.code, None);
        assert!(first.checked);
    }

    use super::*;

    #[test]
    fn meminfo_and_vmstat_become_the_counters() {
        let m = "MemTotal: 16000000 kB\nMemFree: 4000 kB\nActive: 8000 kB\nInactive: 2000 kB\nCached: 6000 kB\nAnonPages: 5000 kB\nSUnreclaim: 400 kB\nKernelStack: 40 kB\nPageTables: 60 kB\nUnevictable: 0 kB\nZswapped: 0 kB\n";
        let v = parse_vm(m, "pswpin 12\npswpout 34\nother 5\n");
        assert_eq!((v.page_size, v.free, v.active, v.inactive, v.file_backed, v.anonymous), (4096, 1000, 2000, 500, 1500, 1250));
        assert_eq!(v.wired, 125);
        assert_eq!((v.swapins, v.swapouts), (12, 34));
        assert_eq!(parse_vm("", "").free, 0, "empty files give zeros, not a crash");
    }

    #[test]
    fn the_speed_cap_and_battery_wear_are_percentages() {
        assert_eq!(speed_limit_pct(2_000_000, 4_000_000), Some(50));
        assert_eq!(speed_limit_pct(4_000_000, 4_000_000), Some(100));
        assert_eq!(speed_limit_pct(0, 4_000_000), None);
        assert_eq!(battery_wear(40_000, 50_000), Some(80));
        assert_eq!(battery_wear(0, 50_000), None);
        assert_eq!(battery_wear(60_000, 50_000), Some(100), "a battery that reports more than its design is capped");
    }

    #[test]
    fn a_btrfs_subvolume_root_names_its_device_before_the_bracket() {
        // this laptop: `findmnt -no SOURCE /` prints /dev/nvme0n1p7[/root]; the drive used to be missed (the page said "no drive information")
        let j = r#"{"blockdevices":[{"name":"nvme0n1","model":"SAMSUNG MZVMA1T0HCLD-00BTW","tran":"nvme","rota":false,"size":1024209543168,"type":"disk","children":[{"name":"nvme0n1p7"}]}]}"#;
        let d = parse_lsblk(j, "/dev/nvme0n1p7[/root]").unwrap();
        assert_eq!((d.device.as_str(), d.solid_state), ("/dev/nvme0n1", Some(true)));
        assert!(parse_lsblk(j, "/dev/nvme0n1p7").is_some(), "a plain device still works");
    }

    #[test]
    fn the_root_disk_is_found_through_its_partitions() {
        let j = r#"{"blockdevices":[{"name":"sda","model":"USB Stick","tran":"usb","rota":true,"size":16000000000,"type":"disk"},
          {"name":"nvme0n1","model":"Samsung SSD 980","tran":"nvme","rota":false,"size":1000204886016,"type":"disk","children":[{"name":"nvme0n1p1"},{"name":"nvme0n1p2"}]}]}"#;
        let d = parse_lsblk(j, "/dev/nvme0n1p2").unwrap();
        assert_eq!((d.device.as_str(), d.media_name.as_str(), d.protocol.as_str(), d.solid_state, d.internal), ("/dev/nvme0n1", "Samsung SSD 980", "NVME", Some(true), Some(true)));
        assert_eq!(d.size, 1000204886016);
        let u = parse_lsblk(j, "sda").unwrap();
        assert_eq!((u.internal, u.solid_state), (Some(false), Some(false)));
        assert!(parse_lsblk(j, "/dev/zzz9").is_none() && parse_lsblk("nope", "x").is_none());
    }

    #[test]
    fn connections_come_from_ss_lines() {
        let t = "tcp ESTAB 0 0 192.168.1.5:44123 142.250.1.1:443 users:((\"firefox\",pid=1234,fd=55))\nudp UNCONN 0 0 0.0.0.0:68 0.0.0.0:* users:((\"NetworkManager\",pid=800,fd=22))\ntcp LISTEN 0 128 127.0.0.1:631 0.0.0.0:*\nbroken\n";
        let c = parse_ss(t);
        assert_eq!(c.len(), 3);
        assert_eq!((c[0].process.as_str(), c[0].pid, c[0].proto.as_str(), c[0].state.as_str(), c[0].remote.as_str()), ("firefox", 1234, "TCP", "ESTABLISHED", "142.250.1.1:443"));
        assert_eq!((c[1].state.as_str(), c[1].remote.as_str()), ("LISTEN", ""));
        assert_eq!((c[2].process.as_str(), c[2].pid), ("", 0), "a socket with no known owner keeps empty fields");
    }

    #[test]
    fn startup_items_are_sorted_into_apps_services_and_the_systems_own() {
        let home = "/home/h";
        assert!(unit_is_user_added("/home/h/.config/systemd/user/syncthing.service", home));
        assert!(unit_is_user_added("/etc/systemd/system/my-backup.service", home));
        assert!(!unit_is_user_added("/usr/lib/systemd/system/auditd.service", home));
        assert!(!unit_is_user_added("/usr/lib/systemd/user/pipewire.service", home));
        let m = parse_fragments("Id=a.service\nFragmentPath=/usr/lib/systemd/system/a.service\n\nId=b.service\nFragmentPath=\n");
        assert_eq!(m.get("a.service").map(|s| s.as_str()), Some("/usr/lib/systemd/system/a.service"));
        assert_eq!(m.get("b.service").map(|s| s.as_str()), Some(""));
        let mine = parse_autostart("/home/h/.config/autostart/syncthing.desktop", "[Desktop Entry]\nName=Syncthing\nExec=syncthing\n", "Your login (autostart entry)");
        assert_eq!(start_kind(&mine), StartKind::App);
        let shipped = parse_autostart("/etc/xdg/autostart/at-spi-dbus-bus.desktop", "[Desktop Entry]\nName=AT-SPI D-Bus Bus\nExec=x\n", "Every user login (autostart entry)");
        assert_eq!(start_kind(&shipped), StartKind::System, "shipped with the system, not the person's own");
        let svc = StartupItem { scope: "Your login (user service)".into(), user_added: true, ..Default::default() };
        assert_eq!(start_kind(&svc), StartKind::Service);
        let sys = StartupItem { scope: "Computer start (system service)".into(), user_added: false, ..Default::default() };
        assert_eq!(start_kind(&sys), StartKind::System);
    }

    #[test]
    fn failed_units_are_parsed_with_their_escapes_and_reasons() {
        let t = "● app-light\\x2dlocker@autostart.service            loaded failed failed Screen Locker\napp-picom@autostart.service loaded failed failed picom\nfoo.service loaded active running not failed\n";
        let v = parse_failed_list(t, true);
        assert_eq!(v.len(), 2, "only the failed ones: {v:?}");
        assert_eq!(v[0].unit, "app-light\\x2dlocker@autostart.service");
        assert_eq!(v[0].title, "Screen Locker");
        let mut u = v[1].clone();
        parse_unit_show("Result=exit-code\nExecMainStatus=1\nInactiveEnterTimestamp=Tue 2026-12-01 09:02:22 EET\n", &mut u);
        assert_eq!((u.result.as_str(), u.exit_status), ("exit-code", Some(1)));
        assert!(explain_failure(&u).contains("exit code 1") && explain_failure(&u).contains("your own services"));
        assert!(explain_failure(&FailedUnit { result: "timeout".into(), ..Default::default() }).contains("in time"));
        assert!(explain_failure(&FailedUnit::default()).contains("no reason"), "an unknown reason is said, not invented");
        assert!(unit_journal("x; reboot.service", true).is_none(), "a unit name is checked before it is passed on");
    }

    /// reads this machine's real failed services (run by hand: `cargo test -p nemo-monitor-core real_failed -- --ignored --nocapture`)
    #[test]
    #[ignore]
    fn real_failed_units_on_this_machine() {
        let v = failed_units();
        for u in &v {
            println!("{} | {} | user={} | {} {:?} | {}", u.unit, u.title, u.user, u.result, u.exit_status, u.since);
        }
        println!("{} failed", v.len());
    }

    #[test]
    fn autostart_entries_and_unit_lists_parse() {
        let t = "[Desktop Entry]\nName=Syncthing Tray\nExec=syncthing-tray --start\nHidden=false\n[Desktop Action x]\nName=Other\n";
        let i = parse_autostart("syncthing.desktop", t, "Your login");
        assert_eq!((i.label.as_str(), i.program.as_str(), i.disabled), ("Syncthing Tray", "syncthing-tray --start", false));
        let off = parse_autostart("x.desktop", "[Desktop Entry]\nExec=x\nX-GNOME-Autostart-enabled=false\n", "s");
        assert!(off.disabled);
        assert_eq!(off.label, "x", "no Name: the file name");
        let r = parse_running("Id=a.service\nMainPID=42\nActiveState=active\n\nId=b.service\nMainPID=0\nActiveState=inactive\n");
        assert_eq!((r.get("a.service"), r.get("b.service")), (Some(&42), None));
        assert_eq!(parse_units("pipewire.service loaded active running PipeWire\nbad line\ndbus.socket x\n"), vec!["pipewire.service"]);
    }

    #[test]
    fn coredumps_and_out_of_memory_kills_become_reports() {
        let j = r#"[{"time":1795000000000000,"pid":4321,"sig":11,"exe":"/usr/bin/firefox","comm":"firefox"},{"time":1795000100000000,"pid":9,"sig":6,"comm":"tool"}]"#;
        let r = parse_coredumps(j);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].process.as_str(), r[0].kind, r[0].epoch), ("firefox", CrashKind::AppCrash, 1795000000));
        assert!(r[0].plain.contains("memory it does not own") && r[1].plain.contains("stopped itself"));
        assert_eq!(r[1].process, "tool", "no exe: the command name");
        assert!(parse_coredumps("[]").is_empty() && parse_coredumps("not json").is_empty());
        let o = parse_oom("1795000200.123 host kernel: Out of memory: Killed process 777 (chrome) total-vm:9000000kB, anon-rss:2097152kB, file-rss:0kB\nnoise\n");
        assert_eq!((o.len(), o[0].process.as_str(), o[0].kind, o[0].epoch), (1, "chrome", CrashKind::Jetsam, 1795000200));
        assert!(o[0].details.iter().any(|d| d.1.contains("2048 MB")));
    }
}
