//! The pages. Each builds a list of cards from the model's data; `kit` draws them. A page that is not drawn here yet says so and opens the classic window on it.

use nemo_monitor_core::diagnostics::{score, worst, Sev};
use nemo_monitor_core::investigate as inv;
use nemo_monitor_core::level;
use nemo_monitor_core::metric::{self, State};
use nemo_monitor_core::nemo::{Problem, St};
use nemo_monitor_core::procact::{self as pa, Action};
use nemo_px::ui::Tone;

use crate::kit::*;
use crate::model::{Act, Fx, Ui, M};

fn sev_mood(s: Sev) -> Mood {
    match s {
        Sev::Good => Mood::Good,
        Sev::Note => Mood::Info,
        Sev::Warn => Mood::Warn,
        Sev::Bad => Mood::Bad,
    }
}

fn words(frac: f32, lo: &str, mid: &str, hi: &str) -> String {
    (if frac < 0.4 { lo } else if frac < 0.8 { mid } else { hi }).to_string()
}

fn load_mood(v: f32, warn: f32, bad: f32) -> Mood {
    if v >= bad {
        Mood::Bad
    } else if v >= warn {
        Mood::Warn
    } else {
        Mood::Good
    }
}

pub fn page(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    match m.tab {
        0 => overview(ui, m, x, y, w),
        1 => health(ui, m, x, y, w),
        2 => processes(ui, m, x, y, w),
        3 => performance(ui, m, x, y, w),
        4 => details(ui, m, x, y, w),
        5 => timeline(ui, m, x, y, w),
        6 => investigate(ui, m, x, y, w),
        10 => hardware(ui, m, x, y, w),
        14 => settings(ui, m, x, y, w),
        _ => classic(ui, m, x, y, w),
    }
}

fn title(ui: &mut Ui, x: i32, y: i32, w: i32, text: &str, sub: &str) -> i32 {
    ui.text_in(nemo_px::font::px(24), nemo_px::gfx::R::new(x, y, w, 30), text, ui.t.text_hi);
    if sub.is_empty() {
        return y + 38;
    }
    let h = ui.wrap(BODY, nemo_px::gfx::R::new(x, y + 32, w, 60), sub, ui.t.text_dim, 3);
    y + 36 + h + 6
}

// ---------------------------------------------------------------- overview

fn overview(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let Some(s) = m.snap.clone() else {
        ui.text_in(BODY, nemo_px::gfx::R::new(x, y + 40, w, 24), "Reading your computer…", ui.t.text_dim);
        return y + 80;
    };
    let mut y = y;
    // the desktop's own health, in one line, when this is a Nemo desktop
    if let Some(f) = &m.health {
        if !matches!(f.health, Err(Problem::NoNemo)) {
            let (sev, line) = health_line(f);
            let b = vec![B::Row(format!("Desktop: {line}"), if sev != Sev::Good { "open ›".into() } else { String::new() }, Act::Tab(1), false, sev_mood(sev))];
            y += card(ui, x, y, w, &b) + GAP;
        }
    }
    let sev = worst(&m.findings);
    let sc = score(&m.findings);
    let (head, sub) = match sev {
        Sev::Good => ("Your computer is healthy", "Everything we looked at is in a normal range."),
        Sev::Note => ("Your computer is doing fine", "A couple of small things are worth knowing about."),
        Sev::Warn => ("Your computer needs a little care", "Something is outside the normal range. It is easy to fix."),
        Sev::Bad => ("Your computer needs attention", "One thing needs action soon. The check-up shows what to do."),
    };
    y += hero(ui, x, y, w, sc, sev_mood(sev), head, sub, vec![("Why is it slow?".into(), Act::Ask(0), Tone::Primary, true), ("Open the check-up".into(), Act::Tab(13), Tone::Plain, true)]);
    let mem = if s.mem_total > 0 { s.mem_used as f32 * 100.0 / s.mem_total as f32 } else { 0.0 };
    let disk = s.disks.iter().find(|d| d.mount == "/").or_else(|| s.disks.first());
    let dused = disk.map(|d| 100.0 - d.avail as f32 * 100.0 / d.total.max(1) as f32).unwrap_or(0.0);
    let net = s.net_rx_bps + s.net_tx_bps;
    let cpu = s.cpu_total / 100.0;
    let h_cpu: Vec<f32> = m.hist.cpu.iter().cloned().collect();
    let h_mem: Vec<f32> = m.hist.mem.iter().cloned().collect();
    let ts = vec![
        Tile { icon: "bolt", name: "speed".into(), big: format!("{:.0}", s.cpu_total), unit: "%".into(), sub: format!("{}: the processor is {} busy.", words(cpu, "calm", "busy", "maxed"), if cpu < 0.4 { "barely" } else if cpu < 0.8 { "fairly" } else { "very" }), frac: cpu, mood: load_mood(s.cpu_total, 60.0, 85.0), hist: h_cpu, act: Act::Tab(3) },
        Tile { icon: "tile", name: "memory".into(), big: format!("{mem:.0}"), unit: "%".into(), sub: format!("{} of {} in use.", level::bytes_words(s.mem_used), level::bytes_words(s.mem_total)), frac: mem / 100.0, mood: load_mood(mem, 75.0, 90.0), hist: h_mem, act: Act::Tab(3) },
        Tile { icon: "folder", name: "storage".into(), big: format!("{dused:.0}"), unit: "% full".into(), sub: format!("{} free on the main disk.", disk.map(|d| level::bytes_words(d.avail)).unwrap_or_default()), frac: dused / 100.0, mood: load_mood(dused, 82.0, 92.0), hist: vec![], act: Act::Tab(8) },
        Tile { icon: "send", name: "internet".into(), big: if net > 100_000 { level::rate(net).split(' ').next().unwrap_or("0").to_string() } else { "0".into() }, unit: if net > 100_000 { level::rate(net).split(' ').nth(1).unwrap_or("").to_string() } else { "quiet".into() }, sub: format!("{} down, {} up.", level::rate(s.net_rx_bps), level::rate(s.net_tx_bps)), frac: (net as f32 / 5e6).min(1.0), mood: Mood::Info, hist: vec![], act: Act::Tab(9) },
    ];
    y += tiles(ui, x, y, w, &ts);
    // what to look at
    let mut todo: Vec<B> = vec![B::Hi("check", "Worth a look".into())];
    let mut any = false;
    for (i, c) in m.findings.iter().filter(|c| c.sev != Sev::Good).take(6).enumerate() {
        any = true;
        todo.push(B::Row(c.title.clone(), String::new(), Act::Pick(i), m.sel == Some(i), sev_mood(c.sev)));
        if m.sel == Some(i) {
            todo.push(B::T(c.short.clone(), Mood::Dim));
            for st in c.steps.iter().take(4) {
                todo.push(B::T(format!("•  {st}"), Mood::Plain));
            }
        }
    }
    if !any {
        todo.push(B::T("Nothing needs doing.".into(), Mood::Good));
    }
    y += card(ui, x, y, w, &todo) + GAP;
    // busiest programs
    let mut by: std::collections::HashMap<String, (f64, u64)> = Default::default();
    for p in &s.procs {
        let e = by.entry(p.app.clone()).or_default();
        e.0 += p.cpu as f64;
        e.1 += p.mem;
    }
    let mut v: Vec<(String, (f64, u64))> = by.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
    let mut c1 = vec![B::Hi("bolt", "Busiest programs".into())];
    for (n, (c, _)) in v.iter().take(5) {
        c1.push(B::Kv(n.clone(), format!("{c:.0} %"), Mood::Plain));
    }
    v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
    let mut c2 = vec![B::Hi("tile", "Most memory".into())];
    for (n, (_, mem)) in v.iter().take(5) {
        c2.push(B::Kv(n.clone(), level::bytes_words(*mem), Mood::Plain));
    }
    columns(ui, x, y, w, &[c1], &[c2])
}

fn health_line(f: &nemo_monitor_core::nemo::Fetched) -> (Sev, String) {
    match &f.health {
        Err(p) => (Sev::Note, p.say()),
        Ok(h) if h.findings.is_empty() => (Sev::Good, "the desktop reports no problems.".into()),
        Ok(h) => {
            let worst = h.findings.iter().map(|x| x.sev).max().map(|s| match s {
                nemo_monitor_core::nemo::Sev::Error => Sev::Bad,
                nemo_monitor_core::nemo::Sev::Warning => Sev::Warn,
                _ => Sev::Note,
            });
            (worst.unwrap_or(Sev::Note), format!("{} thing(s) to look at: {}", h.findings.len(), h.findings[0].what))
        }
    }
}

// ---------------------------------------------------------------- health

fn health(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Desktop health", "What the Nemo desktop says about itself: its checks, the doctor and the restart history.");
    let Some(f) = m.health.clone() else {
        return y + card(ui, x, y, w, &[B::T("Asking the desktop…".into(), Mood::Dim)]);
    };
    let mut cards: Vec<Vec<B>> = vec![];
    match &f.health {
        Err(p) => cards.push(vec![B::H("Health".into()), B::T(p.say(), Mood::Dim)]),
        Ok(h) => {
            let mut c = vec![B::H(format!("Findings ({})", h.findings.len()))];
            if h.findings.is_empty() {
                c.push(B::T("The desktop reports no problems.".into(), Mood::Good));
            }
            for (i, fi) in h.findings.iter().enumerate() {
                let mood = match fi.sev {
                    nemo_monitor_core::nemo::Sev::Error => Mood::Bad,
                    nemo_monitor_core::nemo::Sev::Warning => Mood::Warn,
                    _ => Mood::Info,
                };
                c.push(B::Row(fi.what.clone(), String::new(), Act::Pick(i), m.sel == Some(i), mood));
                if m.sel == Some(i) {
                    c.push(B::T(fi.why.clone(), Mood::Dim));
                    if !fi.fix.is_empty() {
                        c.push(B::T(format!("Fix: {}", fi.fix), Mood::Plain));
                    }
                }
            }
            cards.push(c);
        }
    }
    if let Ok(d) = &f.doctor {
        let mut c = vec![B::H(format!("Doctor · {} problem(s)", d.problems))];
        for s in &d.sections {
            let bad = s.rows.iter().filter(|r| r.st != St::Ok).count();
            c.push(B::Kv(s.title.clone(), if bad == 0 { "all fine".into() } else { format!("{bad} to look at") }, if bad == 0 { Mood::Good } else { Mood::Warn }));
        }
        cards.push(c);
    }
    if let Ok(r) = &f.resilience {
        let mut c = vec![B::H("Restarts and crashes".into())];
        c.push(B::Kv("Shell exits".into(), r.exits.len().to_string(), Mood::Plain));
        c.push(B::Kv("Panics".into(), r.panics.len().to_string(), if r.panics.is_empty() { Mood::Good } else { Mood::Warn }));
        cards.push(c);
    }
    stack(ui, x, y, w, &cards)
}

// ---------------------------------------------------------------- processes

fn processes(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Processes", "The programs running now, busiest first. Pick one to see what it is and what you can do with it.");
    let Some(s) = m.snap.clone() else { return y };
    let mut by: Vec<&nemo_monitor_core::data::ProcInfo> = s.procs.iter().collect();
    by.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));
    let mut list = vec![B::Hi("term", format!("{} processes · bar = share of the processor and of memory", by.len()))];
    for p in by.iter().take(40) {
        let sel = m.sel == Some(p.pid as usize);
        list.push(B::Proc(format!("{} ({})", p.name, p.pid), p.cpu, metric::bytes(p.mem as f64), (p.mem as f32 / s.mem_total.max(1) as f32 * 8.0).min(1.0), Act::Pick(p.pid as usize), sel));
    }
    let mut cards = vec![];
    if let Some(p) = m.sel.and_then(|pid| s.procs.iter().find(|p| p.pid as usize == pid)) {
        let info = nemo_monitor_core::knowledge::describe(p);
        let protected = info.safety == nemo_monitor_core::knowledge::Safety::Never;
        let mine = pa::my_uid();
        let act = |a: Action, label: &str, id: &'static str| -> (String, Act, Tone, bool) { (label.to_string(), Act::Btn(id), if a == Action::ForceEnd { Tone::Danger } else { Tone::Plain }, pa::check(a, p.pid, std::process::id(), pa::owner_of(p.pid), mine, protected).is_ok()) };
        let btns = vec![act(Action::End, "End", "p_end"), act(Action::Pause, "Pause", "p_pause"), act(Action::Resume, "Resume", "p_resume"), act(Action::Nice(10), "Lower priority", "p_nice"), act(Action::ForceEnd, "Force end", "p_kill")];
        let mut c = vec![B::H(format!("{} · pid {}", p.name, p.pid)), B::T(info.beginner.clone(), Mood::Plain), B::Kv("Memory".into(), level::bytes_words(p.mem), Mood::Plain), B::Kv("Processor".into(), format!("{:.0} %", p.cpu), Mood::Plain), B::Kv("Owner".into(), p.user.clone(), Mood::Plain), B::Kv("Can I close it?".into(), info.safety.label().into(), if protected { Mood::Bad } else { Mood::Plain }), B::Gap(4), B::Btns(btns)];
        if protected {
            c.push(B::T(pa::Refusal::Protected.text().into(), Mood::Warn));
        } else if let Err(e) = pa::check(Action::End, p.pid, std::process::id(), pa::owner_of(p.pid), mine, false) {
            c.push(B::T(e.text().into(), Mood::Dim));
        }
        cards.push(c);
    }
    cards.push(list);
    stack(ui, x, y, w, &cards)
}

// ---------------------------------------------------------------- performance, details, timeline

fn performance(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Performance", "Live charts of the last few minutes.");
    let cpu: Vec<f32> = m.hist.cpu.iter().cloned().collect();
    let mem: Vec<f32> = m.hist.mem.iter().cloned().collect();
    let cards = vec![
        vec![B::Hi("bolt", "Processor".into()), B::Chart(cpu.clone(), (cpu.iter().cloned().fold(0.0, f32::max) * 1.4).clamp(20.0, 100.0), format!("now {:.0} %", cpu.last().copied().unwrap_or(0.0)), Mood::Info)],
        vec![B::Hi("tile", "Memory".into()), B::Chart(mem.clone(), 100.0, format!("now {:.0} %", mem.last().copied().unwrap_or(0.0)), Mood::Good)],
    ];
    let mut y = stack(ui, x, y, w, &cards);
    if let Some(s) = &m.snap {
        let mut c = vec![B::Hi("gauge", format!("Cores · {} threads", s.cores.len()))];
        for (i, v) in s.cores.iter().enumerate() {
            c.push(B::Bar(format!("core {i}"), v / 100.0, format!("{v:.0} %"), load_mood(*v, 60.0, 85.0)));
        }
        y += card(ui, x, y, w, &c) + GAP;
    }
    // power and temperature, measured, from the readings
    let h = m.hub.lock().map(|h| h.latest.clone()).unwrap_or_default();
    let mut c = vec![B::Hi("sun", "Power and heat".into())];
    for id in ["bat.power_w", "bat.percent", "cpu.power.pkg_w"] {
        if let Some(r) = h.iter().find(|r| r.id == id) {
            c.push(B::Kv(r.label.clone(), r.shown(), if r.is_ok() { Mood::Plain } else { Mood::Dim }));
        }
    }
    if let Some(r) = nemo_monitor_core::collect::sensors::cpu_package(&h) {
        c.push(B::Kv("Processor temperature".into(), r.shown(), Mood::Plain));
    }
    c.push(B::T("Linux does not report battery use per program, so none is shown and none is guessed.".into(), Mood::Dim));
    y += card(ui, x, y, w, &c) + GAP;
    y
}

fn details(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Details", "Every reading of the machine, with where it comes from. A reading that is missing shows why, never a zero.");
    let h = m.hub.lock().map(|h| h.latest.clone()).unwrap_or_default();
    if h.is_empty() {
        return y + card(ui, x, y, w, &[B::T("Reading the machine…".into(), Mood::Dim)]);
    }
    let groups: &[(&str, &[&str])] = &[("Processor", &["cpu."]), ("Memory", &["mem.", "swap.", "zram.", "vm."]), ("Disks", &["disk."]), ("Power and battery", &["bat", "ac.", "platform."]), ("Graphics", &["gpu."]), ("Network", &["net."]), ("Temperatures", &["temp.", "thermal."]), ("Fans and power sensors", &["fan.", "power."])];
    let mut cards = vec![];
    for (name, pre) in groups {
        let rows: Vec<&metric::Metric> = h.iter().filter(|r| pre.iter().any(|p| r.id.starts_with(p))).collect();
        if rows.is_empty() {
            continue;
        }
        let mut c = vec![B::H(format!("{name} · {} readings", rows.len()))];
        for r in rows {
            let mood = match &r.state {
                State::Ok => Mood::Plain,
                State::Stale => Mood::Warn,
                _ => Mood::Dim,
            };
            c.push(B::Kv(r.label.clone(), r.shown(), mood));
        }
        cards.push(c);
    }
    stack(ui, x, y, w, &cards)
}

fn timeline(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Timeline", "A reading over time, and what happened during it. Turn recording on in Settings to keep a history between sessions.");
    let store = m.hub.lock().ok().and_then(|h| h.store.clone());
    let Some(st) = store else { return y };
    let now = metric::now_ms() as i64;
    let (pts, ev) = st.lock().map(|g| (g.series("cpu.load1", now - 3_600_000, now, 200).unwrap_or_default(), g.events(now - 86_400_000, now).unwrap_or_default())).unwrap_or_default();
    let data: Vec<f32> = pts.iter().map(|p| p.avg as f32).collect();
    let max = data.iter().cloned().fold(1.0, f32::max) * 1.1;
    let mut cards = vec![vec![B::H("Load, last hour".into()), B::Chart(data, max, format!("{} readings", pts.len()), Mood::Info)]];
    let mut e = vec![B::H("Events, last 24 hours".into())];
    if ev.is_empty() {
        e.push(B::T("None recorded.".into(), Mood::Dim));
    }
    for x in ev.iter().rev().take(30) {
        e.push(B::Row(x.title.clone(), x.kind.clone(), Act::Block, false, if x.severity == "error" { Mood::Bad } else if x.severity == "warning" { Mood::Warn } else { Mood::Plain }));
    }
    cards.push(e);
    stack(ui, x, y, w, &cards)
}

// ---------------------------------------------------------------- investigate

fn investigate(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Investigate", "Ask a question. The answer shows what was measured, what was ruled out, how sure it is and what it cannot see.");
    let qs: Vec<(String, Act, Tone, bool)> = inv::QUESTIONS.iter().enumerate().map(|(i, (_, q))| (q.to_string(), Act::Ask(i), Tone::Plain, true)).collect();
    // the buttons wrap onto rows of two so the long questions fit
    let mut cards = vec![];
    for pair in qs.chunks(2) {
        cards.push(pair.to_vec());
    }
    let mut c0 = vec![B::H("What do you want to know?".into())];
    for pair in cards {
        c0.push(B::Btns(pair));
    }
    let mut all = vec![c0];
    if let Some(a) = &m.answer {
        let (word, mood) = match a.verdict {
            inv::Verdict::Found => ("Found", Mood::Warn),
            inv::Verdict::NothingFound => ("Nothing found", Mood::Good),
            inv::Verdict::CannotTell => ("Cannot tell", Mood::Info),
        };
        let sure = match a.confidence {
            inv::Confidence::High => "sure",
            inv::Confidence::Medium => "fairly sure",
            inv::Confidence::Low => "not sure",
        };
        let mut c = vec![B::H(a.question.to_string()), B::Kv(word.into(), sure.into(), mood), B::T(a.summary.clone(), Mood::Plain)];
        let list = |head: &str, items: &[String], c: &mut Vec<B>| {
            if !items.is_empty() {
                c.push(B::Gap(4));
                c.push(B::T(head.into(), Mood::Dim));
                for i in items {
                    c.push(B::T(format!("•  {i}"), Mood::Plain));
                }
            }
        };
        if !a.evidence.is_empty() {
            c.push(B::Gap(4));
            c.push(B::T("What was measured".into(), Mood::Dim));
            for (k, v) in &a.evidence {
                c.push(B::Kv(k.clone(), v.clone(), Mood::Plain));
            }
        }
        list("Likely causes", &a.causes, &mut c);
        list("Ruled out", &a.ruled_out, &mut c);
        list("What to do", &a.actions, &mut c);
        list("What this cannot see", &a.limits, &mut c);
        all.push(c);
    }
    stack(ui, x, y, w, &all)
}

pub fn ask(m: &mut M, i: usize) {
    let Some((id, _)) = inv::QUESTIONS.get(i) else { return };
    if m.tab != 6 && *id != "slow" {
        m.goto(6);
    } else if m.tab != 6 {
        m.goto(6);
    }
    let boot = if *id == "boot" {
        if m.boot_text.is_none() {
            let run = |a: &[&str]| std::process::Command::new("systemd-analyze").args(a).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
            let mut t = run(&[]);
            t.push('\n');
            t.push_str(&run(&["blame"]).lines().take(15).collect::<Vec<_>>().join("\n"));
            m.boot_text = Some(t);
        }
        m.boot_text.clone()
    } else {
        None
    };
    let (cur, store, top_cpu, top_mem) = match m.hub.lock() {
        Ok(h) => (h.latest.clone(), h.store.clone(), h.top_cpu.clone(), h.top_mem.clone()),
        Err(_) => return,
    };
    let Some(store) = store else { return };
    let Ok(g) = store.lock() else { return };
    let input = inv::Input { now_ms: metric::now_ms() as i64, store: &g, cur: &cur, threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1), top_cpu, top_mem, analyze: boot.as_deref() };
    m.answer = Some(inv::run(id, &input));
}

// ---------------------------------------------------------------- hardware, settings, the rest

fn hardware(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Hardware", "What this computer is made of. Serial numbers are never read.");
    let facts = m.hub.lock().map(|h| h.facts.clone()).unwrap_or_default();
    if facts.is_empty() {
        return y + card(ui, x, y, w, &[B::T("Reading the hardware…".into(), Mood::Dim)]);
    }
    let mut secs: Vec<&str> = vec![];
    for f in &facts {
        if !secs.contains(&f.section) {
            secs.push(f.section);
        }
    }
    let mut cards = vec![];
    for s in secs {
        let mut c = vec![B::H(s.to_string())];
        for f in facts.iter().filter(|f| f.section == s) {
            let v = match (&f.value, &f.state) {
                (Some(v), _) => v.clone(),
                (None, State::Denied { why, .. }) => format!("needs permission: {why}"),
                (None, State::Unavailable(why)) => format!("— ({why})"),
                _ => "—".into(),
            };
            c.push(B::Kv(f.key.clone(), v, Mood::Plain));
        }
        cards.push(c);
    }
    stack(ui, x, y, w, &cards)
}

fn settings(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let y = title(ui, x, y, w, "Settings", "The monitor's own history. Recording is off until you turn it on; it stays on this computer.");
    let (readings, events) = m.hub.lock().ok().and_then(|h| h.store.clone()).and_then(|s| s.lock().ok().map(|g| g.count())).unwrap_or((0, 0));
    let rec = m.prefs.record;
    let mut c1 = vec![B::Hi("leaf", "History".into()), B::T("It holds numbers (load, memory, temperatures, battery, disk), the names of the busiest programs and events such as crashes. Nothing is sent anywhere.".into(), Mood::Dim), B::Kv("Recording".into(), if rec { "on".into() } else { "off".into() }, if rec { Mood::Good } else { Mood::Dim }), B::Btns(vec![(if rec { "Turn recording off".into() } else { "Turn recording on".into() }, Act::Btn("rec"), Tone::Primary, true)])];
    c1.push(B::Gap(6));
    c1.push(B::Kv("Keep for".into(), format!("{} days", m.prefs.keep_days), Mood::Plain));
    c1.push(B::Btns([7i64, 30, 90, 365].iter().map(|d| (format!("{d} days"), Act::Btn(match d { 7 => "keep7", 30 => "keep30", 90 => "keep90", _ => "keep365" }), if m.prefs.keep_days == *d { Tone::Primary } else { Tone::Plain }, true)).collect()));
    let mut c2 = vec![B::Hi("folder", "The history file".into()), B::Kv("Readings kept".into(), readings.to_string(), Mood::Plain), B::Kv("Events kept".into(), events.to_string(), Mood::Plain)];
    c2.push(B::Btns(vec![("Export as CSV".into(), Act::Btn("export"), Tone::Plain, true), ("Forget everything".into(), Act::Btn("forget"), Tone::Danger, true)]));
    if m.confirm {
        c2.push(B::T("Erase every reading, event and finding? This cannot be undone.".into(), Mood::Warn));
        c2.push(B::Btns(vec![("Erase".into(), Act::Btn("forget_yes"), Tone::Danger, true), ("Cancel".into(), Act::Btn("forget_no"), Tone::Plain, true)]));
    }
    stack(ui, x, y, w, &[c1, c2])
}

fn classic(ui: &mut Ui, m: &mut M, x: i32, y: i32, w: i32) -> i32 {
    let name = crate::model::TABS[m.tab].0;
    let y = title(ui, x, y, w, name, "");
    let c = vec![B::H("Not drawn in the new look yet".into()), B::T(format!("The {name} page is still being moved into the Nemo look. It works in the classic window."), Mood::Dim), B::Btns(vec![("Open in the classic window".into(), Act::Btn("classic"), Tone::Primary, true)])];
    y + card(ui, x, y, w, &c) + GAP
}

pub fn button(m: &mut M, id: &'static str) {
    let pid = m.sel.map(|p| p as u32);
    let run = |m: &mut M, a: Action, label: &str| {
        let Some(pid) = pid else { return };
        match pa::check(a, pid, std::process::id(), pa::owner_of(pid), pa::my_uid(), false) {
            Err(e) => m.toast(e.text()),
            Ok(()) => match pa::run(a, pid) {
                Ok(()) => m.toast(format!("{label}: done (pid {pid}).")),
                Err(e) => m.toast(format!("{label} failed: {e}")),
            },
        }
    };
    match id {
        "p_end" => run(m, Action::End, "End"),
        "p_pause" => run(m, Action::Pause, "Pause"),
        "p_resume" => run(m, Action::Resume, "Resume"),
        "p_nice" => run(m, Action::Nice(10), "Lower priority"),
        "p_kill" => run(m, Action::ForceEnd, "Force end"),
        "rec" => {
            m.prefs.record = !m.prefs.record;
            m.record_flag.store(m.prefs.record, std::sync::atomic::Ordering::Relaxed);
            let _ = nemo_monitor_core::prefs::save(&m.prefs);
        }
        "keep7" | "keep30" | "keep90" | "keep365" => {
            m.prefs.keep_days = id.trim_start_matches("keep").parse().unwrap_or(90);
            let _ = nemo_monitor_core::prefs::save(&m.prefs);
        }
        "export" => {
            let now = metric::now_ms() as i64;
            let out = nemo_px::paths::home().join(format!("nemo-monitor-{}.csv", now / 1000));
            let csv = m.hub.lock().ok().and_then(|h| h.store.clone()).and_then(|s| s.lock().ok().and_then(|g| g.export_csv("", 0, now).ok()));
            match csv.map(|c| std::fs::write(&out, c)) {
                Some(Ok(())) => m.toast(format!("Written to {}", out.display())),
                _ => m.toast("Could not write the file."),
            }
        }
        "forget" => m.confirm = true,
        "forget_no" => m.confirm = false,
        "forget_yes" => {
            m.confirm = false;
            let ok = m.hub.lock().ok().and_then(|h| h.store.clone()).and_then(|s| s.lock().ok().map(|mut g| g.forget().is_ok())).unwrap_or(false);
            m.toast(if ok { "The history is empty." } else { "Could not erase the history." });
        }
        "classic" => {
            let tab = ["overview", "health", "processes", "performance", "details", "timeline", "investigate", "startup", "storage", "network", "hardware", "cleanup", "history", "diagnostics", "settings"][m.tab];
            m.fx.push(Fx::Spawn("nemo-monitor".into(), vec![("NEMO_MONITOR_TAB".into(), tab.into())]));
        }
        _ => {}
    }
}
