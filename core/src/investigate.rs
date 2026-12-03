//! Investigations: small programs over the stored readings and the current ones that answer a question a person actually asks: why is it slow, why is it
//! hot, what is draining the battery, why is memory growing, why is the disk busy, why was the boot slow, why is the network unstable, why does this app
//! crash. Every answer says what was found, the measurements behind it, when it started, the likely causes, what was ruled out, what to do, **how sure it is
//! and what it cannot see**. "Nothing found" and "cannot tell" are real answers, not failures. No score without its formula (there are no scores here).

use crate::metric::{fmt, Metric, Unit};
use crate::store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Found,
    NothingFound,
    CannotTell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub id: &'static str,
    pub question: &'static str,
    pub verdict: Verdict,
    pub summary: String,
    /// the measurements behind it: (what, the value as shown)
    pub evidence: Vec<(String, String)>,
    pub started_ms: Option<i64>,
    pub causes: Vec<String>,
    pub ruled_out: Vec<String>,
    pub actions: Vec<String>,
    pub confidence: Confidence,
    /// what this investigation cannot see
    pub limits: Vec<String>,
}

pub const QUESTIONS: &[(&str, &str)] = &[
    ("slow", "Why is the computer slow?"),
    ("hot", "Why is it hot?"),
    ("battery", "What is draining the battery?"),
    ("memory", "Why is memory filling up?"),
    ("disk", "Why is the disk busy?"),
    ("boot", "Why was the start slow?"),
    ("network", "Why is the network unstable?"),
    ("crash", "Why does an app keep crashing?"),
];

pub struct Input<'a> {
    pub now_ms: i64,
    pub store: &'a Store,
    /// the readings of this moment
    pub cur: &'a [Metric],
    /// logical CPUs
    pub threads: usize,
    /// (name, percent of one core) and (name, bytes), the busiest now
    pub top_cpu: Vec<(String, f32)>,
    pub top_mem: Vec<(String, u64)>,
    /// the text of `systemd-analyze` and `systemd-analyze blame`, when it was asked
    pub analyze: Option<&'a str>,
}

fn val(cur: &[Metric], id: &str) -> Option<f64> {
    cur.iter().find(|m| m.id == id && m.is_ok()).and_then(|m| m.value)
}
fn text<'a>(cur: &'a [Metric], id: &str) -> Option<&'a str> {
    cur.iter().find(|m| m.id == id && m.is_ok()).and_then(|m| m.text.as_deref())
}
fn show(cur: &[Metric], id: &str) -> Option<(String, String)> {
    cur.iter().find(|m| m.id == id && m.is_ok()).map(|m| (m.label.clone(), m.shown()))
}
fn ev(label: &str, value: String) -> (String, String) {
    (label.to_string(), value)
}
fn hours(h: i64) -> i64 {
    h * 3_600_000
}

fn base(id: &'static str) -> Answer {
    Answer { id, question: QUESTIONS.iter().find(|q| q.0 == id).map(|q| q.1).unwrap_or(""), verdict: Verdict::NothingFound, summary: String::new(), evidence: vec![], started_ms: None, causes: vec![], ruled_out: vec![], actions: vec![], confidence: Confidence::Medium, limits: vec![] }
}

pub fn run(id: &str, i: &Input) -> Answer {
    match id {
        "slow" => slow(i),
        "hot" => hot(i),
        "battery" => battery(i),
        "memory" => memory(i),
        "disk" => disk(i),
        "boot" => boot(i),
        "network" => network(i),
        "crash" => crash(i),
        _ => Answer { summary: "No such question.".into(), verdict: Verdict::CannotTell, ..base("slow") },
    }
}

fn slow(i: &Input) -> Answer {
    let mut a = base("slow");
    let load = val(i.cur, "cpu.load1");
    let psi = val(i.cur, "mem.psi.some.avg10");
    let util = i.cur.iter().filter(|m| m.is_ok() && m.id.starts_with("disk.") && m.id.ends_with(".util_pct")).filter_map(|m| m.value).fold(None, |a: Option<f64>, x| Some(a.map_or(x, |y| y.max(x))));
    if load.is_none() && psi.is_none() && util.is_none() {
        a.verdict = Verdict::CannotTell;
        a.summary = "None of the readings this needs (load, memory pressure, disk activity) is available on this computer.".into();
        a.confidence = Confidence::Low;
        return a;
    }
    let mut found: Vec<String> = vec![];
    if let Some(p) = psi {
        a.evidence.push(ev("Waiting for memory (10 s)", fmt(p, Unit::Percent)));
        if p >= 10.0 {
            found.push(format!("Memory: programs wait for memory {p:.0} % of the time"));
            a.causes.push("Not enough free memory: programs have to wait while the system makes room".into());
            if let Some((n, b)) = i.top_mem.first() {
                a.causes.push(format!("The biggest user is {n} ({})", crate::metric::bytes(*b as f64)));
            }
            a.actions.push("Close the biggest programs, or the browser tabs you do not need".into());
        } else {
            a.ruled_out.push("Memory is not short (little waiting for it)".into());
        }
    }
    if let Some(l) = load {
        let per = l / i.threads.max(1) as f64;
        a.evidence.push(ev("Load now", format!("{l:.2} on {} logical CPUs", i.threads)));
        if per >= 0.9 {
            found.push(format!("Processor: the load is {l:.1} on {} CPUs", i.threads));
            if let Some((n, c)) = i.top_cpu.first() {
                a.causes.push(format!("{n} is using {c:.0} % of a core"));
            }
            a.actions.push("Look at the busiest program in Processes".into());
        } else {
            a.ruled_out.push("The processor is not saturated".into());
        }
    }
    if let Some(u) = util {
        a.evidence.push(ev("Busiest disk", fmt(u, Unit::Percent)));
        let lat = i.cur.iter().filter(|m| m.is_ok() && m.id.ends_with("_lat_ms")).filter_map(|m| m.value).fold(0.0, f64::max);
        if u >= 80.0 || lat >= 50.0 {
            found.push(format!("Disk: {u:.0} % busy, requests wait up to {lat:.0} ms"));
            a.causes.push("Something is reading or writing a lot".into());
            a.actions.push("Open the disk investigation".into());
        } else {
            a.ruled_out.push("The disk is not the bottleneck".into());
        }
    }
    // heat: throttling in the last 15 minutes
    let since = i.now_ms - 15 * 60_000;
    let heat: Vec<_> = i.store.events(since, i.now_ms).unwrap_or_default().into_iter().filter(|e| e.kind == "throttle").collect();
    if !heat.is_empty() {
        found.push("Heat: the processor slowed itself because it got hot".into());
        a.started_ms = heat.first().map(|e| e.at_ms);
        a.causes.push("The cores reached their temperature limit and were slowed".into());
        a.actions.push("Open the heat investigation".into());
    } else {
        a.ruled_out.push("No heat slowdown in the last 15 minutes".into());
    }
    // swap that is merely in use says nothing about slowness (it is normal for it to hold old pages); it is shown only next to real waiting for memory
    if psi.is_some_and(|p| p >= 10.0) {
        if let Some(m) = val(i.cur, "swap.used_pct") {
            a.evidence.push(ev("Swap in use (context: memory is being waited for)", fmt(m, Unit::Percent)));
        }
    }
    if found.is_empty() {
        a.verdict = Verdict::NothingFound;
        a.summary = "Nothing abnormal right now: the processor, memory, disk and heat all look fine. If it was slow a moment ago, look at the timeline for that time.".into();
        a.confidence = Confidence::Medium;
    } else {
        a.verdict = Verdict::Found;
        a.summary = found.join(". ") + ".";
        a.confidence = if found.len() == 1 { Confidence::High } else { Confidence::Medium };
    }
    a.limits.push("It looks at this moment and the last 15 minutes of heat; a slowdown that has passed is on the timeline, not here.".into());
    a.limits.push("It cannot see the graphics card's load on a computer where the driver does not report it, nor a slow network.".into());
    a
}

fn hot(i: &Input) -> Answer {
    let mut a = base("hot");
    let temps: Vec<&Metric> = i.cur.iter().filter(|m| m.is_ok() && m.unit == Unit::Celsius).collect();
    if temps.is_empty() {
        a.verdict = Verdict::CannotTell;
        a.summary = "This computer exposes no temperature sensors, so there is nothing to compare.".into();
        a.confidence = Confidence::Low;
        return a;
    }
    let pkg = crate::collect::sensors::cpu_package(i.cur).and_then(|m| m.value);
    let nvme = temps.iter().filter(|m| m.id.starts_with("temp.nvme")).filter_map(|m| m.value).fold(None, |a: Option<f64>, x| Some(a.map_or(x, |y| y.max(x))));
    let hottest = temps.iter().filter(|m| m.id.starts_with("temp.")).max_by(|x, y| x.value.partial_cmp(&y.value).unwrap_or(std::cmp::Ordering::Equal));
    if let Some(p) = pkg {
        a.evidence.push(ev("CPU package", fmt(p, Unit::Celsius)));
    }
    if let Some(n) = nvme {
        a.evidence.push(ev("SSD (hottest sensor)", fmt(n, Unit::Celsius)));
    }
    if let Some(h) = hottest {
        a.evidence.push(ev("Hottest sensor", format!("{} — {}", h.label, h.shown())));
    }
    for f in i.cur.iter().filter(|m| m.is_ok() && m.unit == Unit::Rpm) {
        a.evidence.push(ev(&f.label, f.shown()));
    }
    let load = val(i.cur, "cpu.load1").unwrap_or(0.0) / i.threads.max(1) as f64;
    let heat = i.store.events(i.now_ms - hours(1), i.now_ms).unwrap_or_default().into_iter().filter(|e| e.kind == "throttle").count();
    let mut found = false;
    if pkg.is_some_and(|p| p >= 85.0) || nvme.is_some_and(|n| n >= 70.0) || heat > 0 {
        found = true;
        a.started_ms = i.store.events(i.now_ms - hours(1), i.now_ms).unwrap_or_default().into_iter().find(|e| e.kind == "throttle").map(|e| e.at_ms);
        if load >= 0.7 {
            a.causes.push(format!("The processor is working hard (load {:.1} per CPU){}", load, i.top_cpu.first().map(|(n, c)| format!(", mostly {n} at {c:.0} %")).unwrap_or_default()));
        }
        if text(i.cur, "platform.profile").is_some_and(|p| p.contains("perf")) {
            a.causes.push("The power profile is on performance: it lets the chip run hotter".into());
            a.actions.push("Switch to the balanced or power-saver profile".into());
        }
        if i.cur.iter().any(|m| m.is_ok() && m.unit == Unit::Rpm && m.value == Some(0.0)) {
            a.causes.push("A fan reports 0 rpm while the machine is hot: it may be stopped or blocked".into());
        }
        if heat > 0 {
            a.causes.push(format!("The processor slowed itself for heat {heat} time(s) in the last hour"));
        }
        a.actions.push("Check that the vents are clear and the computer stands on a hard surface".into());
        a.summary = format!("It is running hot{}.", pkg.map(|p| format!(" (CPU {p:.0} °C)")).unwrap_or_default());
    } else {
        a.summary = "Nothing is hot: the processor and the drive are within normal range and it has not slowed itself for heat in the last hour.".into();
        a.ruled_out.push("No heat slowdown in the last hour".into());
    }
    a.verdict = if found { Verdict::Found } else { Verdict::NothingFound };
    a.confidence = if pkg.is_some() { Confidence::High } else { Confidence::Medium };
    if pkg.is_none() {
        a.limits.push("No sensor is labelled as the CPU package here, so the processor's own temperature is not judged.".into());
    }
    a.limits.push("Surface temperature, the table the computer stands on and the room are not measured.".into());
    a
}

fn battery(i: &Input) -> Answer {
    let mut a = base("battery");
    let Some(pct) = val(i.cur, "bat.percent") else {
        a.verdict = Verdict::CannotTell;
        a.summary = "This computer has no battery, or does not report one.".into();
        a.confidence = Confidence::Low;
        return a;
    };
    let status = text(i.cur, "bat.status").unwrap_or("");
    a.evidence.push(ev("Charge", fmt(pct, Unit::Percent)));
    if let Some(e) = show(i.cur, "bat.status") {
        a.evidence.push(e);
    }
    let draw = val(i.cur, "bat.power_w");
    if let Some(w) = draw {
        a.evidence.push(ev("Power drawn now", fmt(w, Unit::Watt)));
        if let Some(r) = show(i.cur, "bat.runtime_min") {
            a.evidence.push(ev("Time left at this draw (an estimate)", r.1));
        }
        let hour = i.store.series("bat.power_w", i.now_ms - hours(1), i.now_ms, 1).ok().and_then(|s| s.first().map(|p| p.avg));
        if let Some(h) = hour {
            a.evidence.push(ev("Average over the last hour", fmt(h, Unit::Watt)));
        }
    }
    if let Some(w) = show(i.cur, "bat.wear_pct") {
        a.evidence.push(ev("Battery wear", w.1));
    }
    let high = draw.is_some_and(|w| w >= 15.0) && status == "discharging";
    if status != "discharging" && status != "charging" {
        a.summary = format!("The battery is {status}: nothing is draining it.");
        a.verdict = Verdict::NothingFound;
    } else if high {
        a.verdict = Verdict::Found;
        a.summary = format!("The computer is drawing {:.1} W, which empties the battery fast.", draw.unwrap_or(0.0));
        let load = val(i.cur, "cpu.load1").unwrap_or(0.0) / i.threads.max(1) as f64;
        if load >= 0.5 {
            a.causes.push(format!("The processor is busy (load {:.1} per CPU){}", load, i.top_cpu.first().map(|(n, c)| format!(": {n} at {c:.0} %")).unwrap_or_default()));
        } else {
            a.ruled_out.push("The processor is mostly idle".into());
        }
        if val(i.cur, "gpu.0000_01_00_0.awake") == Some(1.0) || i.cur.iter().any(|m| m.id.ends_with(".awake") && m.value == Some(1.0) && !m.id.contains("00_02_0")) {
            a.causes.push("The dedicated graphics card is awake".into());
            a.actions.push("Close what uses the dedicated card, or switch the laptop to its power-saving graphics mode".into());
        } else {
            a.ruled_out.push("The dedicated graphics card is not awake".into());
        }
        if text(i.cur, "platform.profile").is_some_and(|p| p.contains("perf")) {
            a.causes.push("The power profile is on performance".into());
            a.actions.push("Use the balanced or power-saver profile".into());
        }
        if val(i.cur, "cpu.turbo") == Some(1.0) {
            a.causes.push("Turbo boost is allowed: bursts cost power".into());
        }
        a.actions.push("Lower the screen brightness: on most laptops the screen is the largest single draw".into());
    } else {
        a.verdict = Verdict::NothingFound;
        a.summary = format!("The draw is ordinary ({:.1} W): nothing unusual is draining the battery.", draw.unwrap_or(0.0));
    }
    a.confidence = if draw.is_some() { Confidence::Medium } else { Confidence::Low };
    a.limits.push("Linux does not report power per program, so no program is blamed for watts: only what is busy while the draw is high.".into());
    a.limits.push("The screen's brightness and the wireless radios are not measured separately.".into());
    a
}

fn memory(i: &Input) -> Answer {
    let mut a = base("memory");
    let used = i.store.series("mem.used_pct", i.now_ms - hours(6), i.now_ms, 60).unwrap_or_default();
    if used.len() < 5 {
        a.verdict = Verdict::CannotTell;
        a.summary = "There is not enough recorded history yet (the recorder needs a few readings over time) to tell whether memory is growing.".into();
        a.confidence = Confidence::Low;
        a.actions.push("Turn the background recorder on (Settings → recording) and ask again later".into());
        return a;
    }
    let (first, last) = (used.first().map(|p| p.avg).unwrap_or(0.0), used.last().map(|p| p.avg).unwrap_or(0.0));
    let span_h = (used.last().map(|p| p.at_ms).unwrap_or(0) - used.first().map(|p| p.at_ms).unwrap_or(0)) as f64 / 3_600_000.0;
    a.evidence.push(ev("Memory in use, at the start of the window", fmt(first, Unit::Percent)));
    a.evidence.push(ev("Memory in use now", fmt(last, Unit::Percent)));
    a.evidence.push(ev("Window", format!("{span_h:.1} h")));
    if let Some(p) = val(i.cur, "mem.psi.some.avg60") {
        a.evidence.push(ev("Waiting for memory (60 s)", fmt(p, Unit::Percent)));
    }
    let growth = (last - first) / span_h.max(0.1);
    if growth >= 3.0 && last >= 60.0 {
        a.verdict = Verdict::Found;
        a.summary = format!("Memory use grew from {first:.0} % to {last:.0} % in {span_h:.1} h ({growth:.1} points an hour).");
        a.started_ms = used.first().map(|p| p.at_ms);
        // which programs grew: the recorded memory of the top ones
        let mut grew: Vec<(String, f64)> = vec![];
        for id in i.store.ids().unwrap_or_default().into_iter().filter(|x| x.starts_with("proc.mem.")) {
            let s = i.store.series(&id, i.now_ms - hours(6), i.now_ms, 2).unwrap_or_default();
            if let (Some(f), Some(l)) = (s.first(), s.last()) {
                if l.avg - f.avg > 100.0 * 1024.0 * 1024.0 {
                    grew.push((id.trim_start_matches("proc.mem.").to_string(), l.avg - f.avg));
                }
            }
        }
        grew.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
        for (n, d) in grew.iter().take(3) {
            a.causes.push(format!("{n} grew by {}", crate::metric::bytes(*d)));
        }
        if grew.is_empty() {
            a.causes.push("No single recorded program grew by more than 100 MiB: the growth is spread out or in the file cache".into());
        }
        a.actions.push("Restart the program that grew most; if it grows again, it may leak".into());
    } else {
        a.verdict = Verdict::NothingFound;
        a.summary = format!("Memory use is steady ({first:.0} % → {last:.0} % over {span_h:.1} h).");
        a.ruled_out.push("No steady growth in the recorded window".into());
    }
    a.confidence = if used.len() >= 20 { Confidence::Medium } else { Confidence::Low };
    a.limits.push("Per-program growth is known only for the biggest programs the recorder wrote down (about one reading a minute).".into());
    a.limits.push("The file cache fills on purpose and is counted as available: it is not a leak.".into());
    a
}

fn disk(i: &Input) -> Answer {
    let mut a = base("disk");
    let busy: Vec<&Metric> = i.cur.iter().filter(|m| m.is_ok() && m.id.starts_with("disk.") && m.id.ends_with(".util_pct")).collect();
    let Some(top) = busy.iter().max_by(|x, y| x.value.partial_cmp(&y.value).unwrap_or(std::cmp::Ordering::Equal)) else {
        a.verdict = Verdict::CannotTell;
        a.summary = "No disk activity reading is available yet (it needs two readings, a few seconds apart).".into();
        a.confidence = Confidence::Low;
        return a;
    };
    let dev = top.id.trim_start_matches("disk.").trim_end_matches(".util_pct").to_string();
    let g = |w: &str| val(i.cur, &format!("disk.{dev}.{w}"));
    a.evidence.push(ev(&format!("{dev} busy"), top.shown()));
    for (w, label) in [("read_bps", "Reading"), ("write_bps", "Writing"), ("read_iops", "Reads per second"), ("write_iops", "Writes per second"), ("read_lat_ms", "Read wait"), ("write_lat_ms", "Write wait"), ("queue", "Requests waiting")] {
        if let Some(m) = show(i.cur, &format!("disk.{dev}.{w}")) {
            a.evidence.push(ev(label, m.1));
        }
    }
    let avg30 = i.store.series(&format!("disk.{dev}.util_pct"), i.now_ms - 30 * 60_000, i.now_ms, 1).ok().and_then(|s| s.first().map(|p| p.avg));
    if let Some(x) = avg30 {
        a.evidence.push(ev("Average busy, last 30 minutes", fmt(x, Unit::Percent)));
    }
    let lat = g("read_lat_ms").unwrap_or(0.0).max(g("write_lat_ms").unwrap_or(0.0));
    if top.value.unwrap_or(0.0) >= 70.0 || lat >= 30.0 {
        a.verdict = Verdict::Found;
        a.summary = format!("{dev} is {:.0} % busy and requests wait up to {lat:.0} ms.", top.value.unwrap_or(0.0));
        let w = g("write_bps").unwrap_or(0.0);
        let r = g("read_bps").unwrap_or(0.0);
        a.causes.push(if w > r * 2.0 { "Mostly writing: a download, an update, a build, or a program saving a lot".to_string() } else if r > w * 2.0 { "Mostly reading: a search or index, a scan, a large file being opened, or the system paging memory back in".to_string() } else { "Reading and writing at the same time".to_string() });
        if val(i.cur, "mem.psi.some.avg10").is_some_and(|p| p >= 10.0) {
            a.causes.push("Memory is short: programs are waiting for it, and making room adds work for the disk".into());
        }
        if g("kind").is_none() && i.cur.iter().any(|m| m.id == format!("disk.{dev}.kind") && m.text.as_deref() == Some("spinning disk")) {
            a.causes.push("It is a spinning disk: many small requests make it slow by nature".into());
        }
        a.actions.push("Wait for the job to finish, or find it in Processes (sort by disk)".into());
    } else {
        a.verdict = Verdict::NothingFound;
        a.summary = format!("The disk is not busy ({:.0} %, waits under {lat:.0} ms).", top.value.unwrap_or(0.0));
        a.ruled_out.push("No long waits for the disk".into());
    }
    a.confidence = Confidence::Medium;
    a.limits.push("Linux shows disk activity per program only for programs you own and only as totals, so no program is blamed for the rate.".into());
    a
}

/// the numbers of `systemd-analyze`: (kernel s, userspace s, the slowest units by name and seconds) from its "Startup finished in …" line and `blame` lines
pub fn parse_analyze(t: &str) -> (Option<f64>, Option<f64>, Vec<(String, f64)>) {
    let secs = |s: &str| -> Option<f64> {
        let s = s.trim();
        if let Some(m) = s.strip_suffix("min") {
            return m.trim().parse::<f64>().ok().map(|x| x * 60.0);
        }
        if let Some(x) = s.strip_suffix("ms") {
            return x.trim().parse::<f64>().ok().map(|x| x / 1000.0);
        }
        s.strip_suffix('s').and_then(|x| x.trim().parse::<f64>().ok())
    };
    let part = |label: &str| -> Option<f64> {
        let line = t.lines().find(|l| l.contains("Startup finished"))?;
        let after = line.split(label).next()?;
        // the number before " (kernel)" is the last token(s) of `after`
        let toks: Vec<&str> = after.split(" + ").last()?.split_whitespace().collect();
        let n = toks.iter().rev().take(2).rev().cloned().collect::<Vec<_>>().join("");
        secs(&n).or_else(|| toks.last().and_then(|x| secs(x)))
    };
    let mut blame: Vec<(String, f64)> = vec![];
    for l in t.lines() {
        let mut it = l.split_whitespace();
        if let (Some(a), Some(b)) = (it.next(), it.last()) {
            if b.ends_with(".service") || b.ends_with(".mount") || b.ends_with(".device") {
                // «1min 3.2s unit» or «3.201s unit» or «120ms unit»
                let head: Vec<&str> = l.split_whitespace().collect();
                let words = head.len().saturating_sub(1);
                let dur = head[..words].join("");
                if let Some(s) = secs(&dur).or_else(|| secs(a)) {
                    blame.push((b.to_string(), s));
                }
            }
        }
    }
    (part("(kernel)"), part("(userspace)"), blame)
}

fn boot(i: &Input) -> Answer {
    let mut a = base("boot");
    let Some(text) = i.analyze else {
        a.verdict = Verdict::CannotTell;
        a.summary = "The start time was not measured: `systemd-analyze` was not asked, or this computer does not use systemd.".into();
        a.confidence = Confidence::Low;
        return a;
    };
    let (k, u, blame) = parse_analyze(text);
    if k.is_none() && u.is_none() {
        a.verdict = Verdict::CannotTell;
        a.summary = "`systemd-analyze` answered in a form this monitor does not read.".into();
        a.confidence = Confidence::Low;
        return a;
    }
    if let Some(k) = k {
        a.evidence.push(ev("Kernel", format!("{k:.1} s")));
    }
    if let Some(u) = u {
        a.evidence.push(ev("Services (userspace)", format!("{u:.1} s")));
    }
    for (n, s) in blame.iter().take(5) {
        a.evidence.push(ev(n, format!("{s:.1} s")));
    }
    let total = k.unwrap_or(0.0) + u.unwrap_or(0.0);
    let slow_unit = blame.iter().find(|(n, s)| *s >= 8.0 && !n.contains("plymouth") && !n.contains("wait-online"));
    if total >= 45.0 || slow_unit.is_some() {
        a.verdict = Verdict::Found;
        a.summary = format!("The start took {total:.0} s{}.", slow_unit.map(|(n, s)| format!("; {n} alone took {s:.0} s")).unwrap_or_default());
        if let Some((n, _)) = slow_unit {
            a.causes.push(format!("{n} is the slowest part"));
            a.actions.push(format!("Look at what {n} does (Startup & services) and whether it must run at boot"));
        }
        if blame.iter().any(|(n, s)| n.contains("wait-online") && *s >= 5.0) {
            a.causes.push("The system waits for the network before it goes on".into());
            a.actions.push("If nothing needs the network at boot, the wait-online service can be disabled".into());
        }
    } else {
        a.verdict = Verdict::NothingFound;
        a.summary = format!("The start took {total:.0} s: ordinary.");
    }
    a.confidence = Confidence::High;
    a.limits.push("It measures up to the point the system says it has finished starting; apps that start after you log in are not counted.".into());
    a
}

fn network(i: &Input) -> Answer {
    let mut a = base("network");
    let flaps: Vec<&Metric> = i.cur.iter().filter(|m| m.is_ok() && m.id.ends_with(".carrier_changes")).collect();
    let errs: f64 = i.cur.iter().filter(|m| m.is_ok() && m.id.starts_with("net.") && m.id.ends_with(".errors")).filter_map(|m| m.value).sum();
    let drops: f64 = i.cur.iter().filter(|m| m.is_ok() && m.id.starts_with("net.") && m.id.ends_with(".drops")).filter_map(|m| m.value).sum();
    let loss = val(i.cur, "net.ping.loss_pct");
    let rtt = val(i.cur, "net.ping.rtt_ms");
    if flaps.is_empty() && loss.is_none() && errs == 0.0 && drops == 0.0 && !i.cur.iter().any(|m| m.id.starts_with("net.")) {
        a.verdict = Verdict::CannotTell;
        a.summary = "No network readings are available on this computer.".into();
        a.confidence = Confidence::Low;
        return a;
    }
    for f in &flaps {
        a.evidence.push(ev(&f.label, f.shown()));
    }
    a.evidence.push(ev("Errors (all interfaces, since boot)", fmt(errs, Unit::Count)));
    a.evidence.push(ev("Dropped packets (since boot)", fmt(drops, Unit::Count)));
    if let Some(l) = loss {
        a.evidence.push(ev("Packet loss to the chosen host", fmt(l, Unit::Percent)));
    }
    if let Some(r) = rtt {
        a.evidence.push(ev("Round trip", fmt(r, Unit::Millis)));
    }
    // flaps in the recorded history: how many times did the link change in the last day
    let mut flaps_day = 0.0;
    for f in &flaps {
        if let Ok(s) = i.store.series(&f.id, i.now_ms - hours(24), i.now_ms, 1000) {
            if let (Some(x), Some(y)) = (s.first(), s.last()) {
                flaps_day += (y.max - x.min).max(0.0);
            }
        }
    }
    let mut found = vec![];
    if flaps_day >= 4.0 {
        found.push(format!("The link went up or down {flaps_day:.0} times in the last day"));
        a.causes.push("A weak wireless signal, a loose cable, or the router restarting".into());
        a.actions.push("Move closer to the router or try a cable; look at the router's own log".into());
    }
    if loss.is_some_and(|l| l >= 5.0) {
        found.push(format!("{:.0} % of the test packets were lost", loss.unwrap_or(0.0)));
        a.causes.push("The connection to the internet (or to that host) is dropping packets".into());
    }
    if rtt.is_some_and(|r| r >= 150.0) {
        found.push(format!("The round trip takes {:.0} ms", rtt.unwrap_or(0.0)));
    }
    if errs + drops >= 100.0 {
        a.causes.push(format!("{} errors and drops since boot on the interfaces",errs + drops));
    }
    if found.is_empty() {
        a.verdict = Verdict::NothingFound;
        a.summary = "The network looks stable: the link has not flapped much, and no loss was measured.".into();
        if loss.is_none() {
            a.limits.push("No host was chosen for a loss test (Settings → network): only the link and the counters were looked at.".into());
        }
    } else {
        a.verdict = Verdict::Found;
        a.summary = found.join(". ") + ".";
    }
    a.confidence = if loss.is_some() { Confidence::Medium } else { Confidence::Low };
    a.limits.push("It cannot see the router, the provider or a slow website: only this computer's side of the connection.".into());
    a
}

fn crash(i: &Input) -> Answer {
    let mut a = base("crash");
    let ev_all = i.store.events(i.now_ms - 7 * 24 * 3_600_000, i.now_ms).unwrap_or_default();
    let crashes: Vec<_> = ev_all.iter().filter(|e| e.kind == "crash" || e.kind == "oom").collect();
    if crashes.is_empty() {
        a.verdict = Verdict::NothingFound;
        a.summary = "No program crashed or was killed for memory in the last 7 days (as far as the recorded history goes).".into();
        a.confidence = Confidence::Medium;
        a.limits.push("Only crashes the system recorded (coredumps and memory kills) are seen: a program that simply closed itself is not.".into());
        return a;
    }
    let mut by: std::collections::HashMap<&str, Vec<&crate::store::Event>> = Default::default();
    for e in &crashes {
        by.entry(e.title.split(" crashed").next().unwrap_or(&e.title)).or_default().push(e);
    }
    let mut worst: Vec<(&str, usize)> = by.iter().map(|(k, v)| (*k, v.len())).collect();
    worst.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(y.0)));
    for (n, c) in worst.iter().take(5) {
        a.evidence.push(ev(n, format!("{c} time(s) in 7 days")));
    }
    let (n, c) = worst[0];
    a.verdict = Verdict::Found;
    a.started_ms = by[n].iter().map(|e| e.at_ms).min();
    a.summary = format!("{n} crashed {c} time(s) in the last 7 days{}.", if worst.len() > 1 { format!(" (and {} other program(s))", worst.len() - 1) } else { String::new() });
    let oom = by[n].iter().any(|e| e.kind == "oom");
    if oom {
        a.causes.push("It was killed because the system ran out of memory".into());
        a.actions.push("Close other programs while it runs, or add memory/swap".into());
    }
    if let Some(e) = by[n].first() {
        if !e.detail.is_empty() {
            a.causes.push(e.detail.clone());
        }
    }
    if c >= 3 {
        a.actions.push("Update it, or remove its settings/cache; if it keeps happening, report it with the crash details".into());
    }
    a.confidence = if c >= 3 { Confidence::High } else { Confidence::Medium };
    a.limits.push("The monitor sees that and when it crashed and the signal, not the bug inside the program.".into());
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Event;

    fn m(id: &str, v: f64, unit: Unit) -> Metric {
        Metric::ok(id, id, v, unit, "t", 1)
    }
    fn word(id: &str, t: &str) -> Metric {
        Metric::word(id, id, t, "t", 1)
    }
    fn input<'a>(store: &'a Store, cur: &'a [Metric]) -> Input<'a> {
        Input { now_ms: 100_000_000, store, cur, threads: 8, top_cpu: vec![("firefox".into(), 380.0)], top_mem: vec![("firefox".into(), 5_000_000_000)], analyze: None }
    }

    #[test]
    fn slow_with_no_readings_cannot_tell_and_with_calm_readings_finds_nothing() {
        let s = Store::in_memory();
        let a = run("slow", &input(&s, &[]));
        assert_eq!((a.verdict, a.confidence), (Verdict::CannotTell, Confidence::Low));
        let cur = [m("cpu.load1", 0.5, Unit::Count), m("mem.psi.some.avg10", 0.0, Unit::Percent), m("disk.nvme0n1.util_pct", 3.0, Unit::Percent)];
        let a = run("slow", &input(&s, &cur));
        assert_eq!(a.verdict, Verdict::NothingFound);
        assert!(a.ruled_out.len() >= 3, "it says what it ruled out: {:?}", a.ruled_out);
        assert!(!a.limits.is_empty(), "and what it cannot see");
    }

    #[test]
    fn slow_names_memory_and_the_biggest_user_when_programs_wait_for_memory() {
        let s = Store::in_memory();
        let cur = [m("cpu.load1", 0.5, Unit::Count), m("mem.psi.some.avg10", 25.0, Unit::Percent)];
        let a = run("slow", &input(&s, &cur));
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.summary.contains("Memory") && a.summary.contains("25"), "{}", a.summary);
        assert!(a.causes.iter().any(|c| c.contains("firefox")));
        assert!(a.actions.iter().any(|c| c.contains("Close")));
        assert!(a.ruled_out.iter().any(|r| r.contains("processor is not saturated")));
    }

    #[test]
    fn slow_names_the_processor_when_the_load_is_high_and_heat_from_the_history() {
        let s = Store::in_memory();
        s.add_event(&Event { at_ms: 99_500_000, kind: "throttle".into(), severity: "warning".into(), title: "hot".into(), detail: String::new(), source: "t".into(), key: "1".into() }).unwrap();
        let cur = [m("cpu.load1", 9.0, Unit::Count), m("mem.psi.some.avg10", 0.0, Unit::Percent)];
        let a = run("slow", &input(&s, &cur));
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.summary.contains("Processor") && a.summary.contains("Heat"), "{}", a.summary);
        assert_eq!(a.started_ms, Some(99_500_000), "when the heat started");
        assert_eq!(a.confidence, Confidence::Medium, "two findings: less sure which is the cause");
    }

    #[test]
    fn hot_needs_sensors_and_uses_the_drivers_own_package_label() {
        let s = Store::in_memory();
        assert_eq!(run("hot", &input(&s, &[])).verdict, Verdict::CannotTell);
        let cool = [m("temp.coretemp.package_id_0", 55.0, Unit::Celsius), m("fan.asus.cpu_fan", 2200.0, Unit::Rpm), m("cpu.load1", 1.0, Unit::Count)];
        let a = run("hot", &input(&s, &cool));
        assert_eq!(a.verdict, Verdict::NothingFound);
        assert_eq!(a.confidence, Confidence::High, "a labelled package sensor");
        let hot = [m("temp.coretemp.package_id_0", 93.0, Unit::Celsius), m("fan.asus.cpu_fan", 0.0, Unit::Rpm), m("cpu.load1", 7.0, Unit::Count), word("platform.profile", "performance")];
        let a = run("hot", &input(&s, &hot));
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.causes.iter().any(|c| c.contains("0 rpm")) && a.causes.iter().any(|c| c.contains("performance")) && a.causes.iter().any(|c| c.contains("firefox")), "{:?}", a.causes);
        // only a thermal zone, no label: the CPU is not judged and the answer says so
        let zone = [m("thermal.x86_pkg_temp", 60.0, Unit::Celsius)];
        assert!(run("hot", &input(&s, &zone)).limits.iter().any(|l| l.contains("No sensor is labelled")));
    }

    #[test]
    fn battery_blames_what_is_busy_never_a_program_for_watts() {
        let s = Store::in_memory();
        assert_eq!(run("battery", &input(&s, &[])).verdict, Verdict::CannotTell);
        let calm = [m("bat.percent", 70.0, Unit::Percent), word("bat.status", "discharging"), m("bat.power_w", 8.0, Unit::Watt), m("cpu.load1", 0.3, Unit::Count)];
        let a = run("battery", &input(&s, &calm));
        assert_eq!(a.verdict, Verdict::NothingFound);
        let busy = [m("bat.percent", 70.0, Unit::Percent), word("bat.status", "discharging"), m("bat.power_w", 22.0, Unit::Watt), m("cpu.load1", 6.0, Unit::Count), word("platform.profile", "performance"), m("gpu.0000_01_00_0.awake", 1.0, Unit::Flag)];
        let a = run("battery", &input(&s, &busy));
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.causes.iter().any(|c| c.contains("firefox")) && a.causes.iter().any(|c| c.contains("dedicated graphics")) && a.causes.iter().any(|c| c.contains("performance")), "{:?}", a.causes);
        assert!(a.limits.iter().any(|l| l.contains("not report power per program")), "the limit about per-program watts is always said");
        let full = [m("bat.percent", 100.0, Unit::Percent), word("bat.status", "full")];
        assert!(run("battery", &input(&s, &full)).summary.contains("nothing is draining"));
    }

    #[test]
    fn memory_growth_needs_history_and_names_the_programs_that_grew() {
        let mut s = Store::in_memory();
        assert_eq!(run("memory", &input(&s, &[])).verdict, Verdict::CannotTell, "no history yet");
        let now = 100_000_000u64;
        let mut v = vec![];
        for k in 0..30u64 {
            let at = now - (30 - k) * 600_000; // every 10 minutes over 5 hours
            v.push(Metric::ok("mem.used_pct", "m", 40.0 + k as f64 * 1.5, Unit::Percent, "t", at));
            v.push(Metric::ok("proc.mem.firefox", "f", 1.0e9 + k as f64 * 8.0e7, Unit::Bytes, "t", at));
            v.push(Metric::ok("proc.mem.steady", "s", 5.0e8, Unit::Bytes, "t", at));
        }
        s.append(&v).unwrap();
        let a = run("memory", &input(&s, &[]));
        assert_eq!(a.verdict, Verdict::Found, "{}", a.summary);
        assert!(a.causes.iter().any(|c| c.starts_with("firefox grew")), "{:?}", a.causes);
        assert!(!a.causes.iter().any(|c| c.contains("steady")), "a program that did not grow is not named");
        let mut flat = Store::in_memory();
        flat.append(&(0..30u64).map(|k| Metric::ok("mem.used_pct", "m", 45.0, Unit::Percent, "t", now - (30 - k) * 600_000)).collect::<Vec<_>>()).unwrap();
        assert_eq!(run("memory", &input(&flat, &[])).verdict, Verdict::NothingFound);
    }

    #[test]
    fn disk_says_what_kind_of_load_it_is_and_that_programs_cannot_be_blamed_for_the_rate() {
        let s = Store::in_memory();
        assert_eq!(run("disk", &input(&s, &[])).verdict, Verdict::CannotTell);
        let cur = [m("disk.nvme0n1.util_pct", 92.0, Unit::Percent), m("disk.nvme0n1.write_bps", 400e6, Unit::BytesPerSec), m("disk.nvme0n1.read_bps", 1e6, Unit::BytesPerSec), m("disk.nvme0n1.write_lat_ms", 45.0, Unit::Millis)];
        let a = run("disk", &input(&s, &cur));
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.causes[0].contains("Mostly writing"), "{:?}", a.causes);
        assert!(a.limits.iter().any(|l| l.contains("not blamed") || l.contains("no program is blamed")));
        let idle = [m("disk.nvme0n1.util_pct", 2.0, Unit::Percent)];
        assert_eq!(run("disk", &input(&s, &idle)).verdict, Verdict::NothingFound);
    }

    #[test]
    fn systemd_analyze_is_read_and_a_slow_unit_is_named() {
        let t = "Startup finished in 6.2s (firmware) + 4.1s (loader) + 3.5s (kernel) + 38.2s (userspace) = 52.0s\ngraphical.target reached after 38.1s in userspace.\n";
        let (k, u, _) = parse_analyze(t);
        assert_eq!((k, u), (Some(3.5), Some(38.2)));
        let blame = "Startup finished in 3.5s (kernel) + 40.0s (userspace) = 43.5s\n 25.301s NetworkManager-wait-online.service\n 12.002s docker.service\n  1.2s foo.service\n 800ms bar.service\n";
        let (_, _, b) = parse_analyze(blame);
        assert_eq!(b.len(), 4);
        assert_eq!(b[0].0, "NetworkManager-wait-online.service");
        assert!((b[3].1 - 0.8).abs() < 1e-9, "milliseconds");
        let s = Store::in_memory();
        let mut inp = input(&s, &[]);
        inp.analyze = Some(blame);
        let a = run("boot", &inp);
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.summary.contains("docker.service"), "the wait-online unit is explained separately: {}", a.summary);
        assert!(a.causes.iter().any(|c| c.contains("waits for the network")));
        inp.analyze = Some("Startup finished in 2.0s (kernel) + 9.0s (userspace) = 11.0s\n");
        assert_eq!(run("boot", &inp).verdict, Verdict::NothingFound);
        inp.analyze = Some("nonsense");
        assert_eq!(run("boot", &inp).verdict, Verdict::CannotTell);
        inp.analyze = None;
        assert_eq!(run("boot", &inp).verdict, Verdict::CannotTell);
    }

    #[test]
    fn network_counts_link_flaps_from_the_history_and_says_when_no_host_was_tested() {
        let mut s = Store::in_memory();
        let now = 100_000_000u64;
        let flaps: Vec<Metric> = (0..10u64).map(|k| Metric::ok("net.wlan0.carrier_changes", "wlan0 flaps", 2.0 + k as f64, Unit::Count, "t", now - (10 - k) * 3_600_000)).collect();
        s.append(&flaps).unwrap();
        let cur = [m("net.wlan0.carrier_changes", 12.0, Unit::Count), m("net.wlan0.errors", 0.0, Unit::Count), m("net.wlan0.drops", 0.0, Unit::Count)];
        let a = run("network", &input(&s, &cur));
        assert_eq!(a.verdict, Verdict::Found, "{}", a.summary);
        assert!(a.summary.contains("went up or down"));
        let quiet = Store::in_memory();
        let a = run("network", &input(&quiet, &cur));
        assert_eq!(a.verdict, Verdict::NothingFound);
        assert!(a.limits.iter().any(|l| l.contains("No host was chosen")));
        assert_eq!(run("network", &input(&quiet, &[])).verdict, Verdict::CannotTell);
        let lossy = [m("net.ping.loss_pct", 30.0, Unit::Percent), m("net.ping.rtt_ms", 220.0, Unit::Millis)];
        let a = run("network", &input(&quiet, &lossy));
        assert!(a.summary.contains("30 %") && a.summary.contains("220 ms"), "{}", a.summary);
    }

    #[test]
    fn crash_groups_by_program_and_says_how_often() {
        let s = Store::in_memory();
        let day = 86_400_000i64;
        let mk = |t: i64, name: &str, kind: &str, k: &str| Event { at_ms: 100_000_000 - t, kind: kind.into(), severity: "warning".into(), title: format!("{name} crashed (SIGSEGV)"), detail: "It touched memory it should not.".into(), source: "coredump".into(), key: k.into() };
        let a = run("crash", &input(&s, &[]));
        assert_eq!(a.verdict, Verdict::NothingFound);
        for (i, t) in [day, 2 * day, 3 * day].iter().enumerate() {
            s.add_event(&mk(*t, "obs", "crash", &format!("k{i}"))).unwrap();
        }
        s.add_event(&mk(day, "gimp", "oom", "g1")).unwrap();
        let a = run("crash", &input(&s, &[]));
        assert_eq!(a.verdict, Verdict::Found);
        assert!(a.summary.starts_with("obs crashed 3 time(s)") && a.summary.contains("1 other"), "{}", a.summary);
        assert_eq!(a.confidence, Confidence::High);
        assert_eq!(a.started_ms, Some(100_000_000 - 3 * day));
        assert!(a.actions.iter().any(|x| x.contains("Update")));
    }

    #[test]
    fn every_question_has_an_investigation_and_an_unknown_one_is_said() {
        let s = Store::in_memory();
        for (id, q) in QUESTIONS {
            let a = run(id, &input(&s, &[]));
            assert_eq!(a.id, *id);
            assert_eq!(a.question, *q);
            assert!(!a.summary.is_empty(), "{id}");
        }
        assert_eq!(run("nope", &input(&s, &[])).verdict, Verdict::CannotTell);
    }
}
