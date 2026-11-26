//! Reports: a self-contained, printable HTML page (opens in the browser) and a tidy plain-text
//! version. Wording follows the level the user is viewing: Beginner reads like a letter,
//! Technical adds the numbers, Advanced adds evidence, sources and raw facts.

use crate::data::{CrashReport, Slow, Snapshot};
use crate::diagnostics::{score, worst, Cat, Check, Sev};
use crate::history::{stamp, DayUsage};
use crate::level::{self, Level};
use crate::why::Why;

pub struct Input<'a> {
    pub snap: &'a Snapshot,
    pub slow: &'a Slow,
    pub checks: &'a [Check],
    pub level: Level,
    pub why: Option<&'a Why>,
    pub usage: &'a DayUsage,
    pub cleanup: Option<(u64, u64, u64)>, // files scanned, bytes scanned, reclaimable bytes
    pub crashes: &'a [CrashReport],
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn sev_class(s: Sev) -> &'static str {
    match s {
        Sev::Good => "good",
        Sev::Note => "note",
        Sev::Warn => "warn",
        Sev::Bad => "bad",
    }
}

fn sev_glyph(s: Sev) -> &'static str {
    match s {
        Sev::Good => "&#10003;",
        Sev::Note => "i",
        Sev::Warn => "!",
        Sev::Bad => "&#10005;",
    }
}

fn sev_word(l: Level, s: Sev) -> &'static str {
    match (l, s) {
        (Level::Beginner, Sev::Good) => "All good",
        (Level::Beginner, Sev::Note) => "Worth knowing",
        (Level::Beginner, Sev::Warn) => "Needs a look",
        (Level::Beginner, Sev::Bad) => "Needs action",
        (_, s) => s.label(),
    }
}

const CSS: &str = r#"
:root{--bg:#f4f6fb;--card:#fff;--ink:#16203a;--dim:#5b6785;--line:#e1e6f2;--good:#0f9d6b;--note:#1479c9;--warn:#c28100;--bad:#d03a4c;--accent:#3b6ef5}
@media (prefers-color-scheme:dark){:root{--bg:#0f172a;--card:#182134;--ink:#eef2f9;--dim:#a3b1c6;--line:#2a344d;--good:#34d399;--note:#38bdf8;--warn:#fbbf24;--bad:#f87171;--accent:#7aa2ff}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.55 -apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI",Roboto,Helvetica,Arial,sans-serif}
.wrap{max-width:860px;margin:0 auto;padding:36px 20px 70px}
header h1{font-size:30px;margin:0 0 4px;letter-spacing:-.02em}
header .meta{color:var(--dim);font-size:14px}
.badge{display:inline-block;border:1px solid var(--line);border-radius:99px;padding:2px 12px;font-size:12.5px;color:var(--dim);margin-right:6px}
h2{font-size:20px;margin:34px 0 12px;letter-spacing:-.01em}
h3{font-size:15px;margin:0 0 4px}
.card{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:18px 20px;margin:0 0 12px;break-inside:avoid}
.hero{display:flex;gap:22px;align-items:center}
.ring{--p:0;width:112px;height:112px;border-radius:50%;flex:none;display:grid;place-items:center;background:conic-gradient(var(--c) calc(var(--p)*1%),var(--line) 0)}
.ring>div{width:86px;height:86px;border-radius:50%;background:var(--card);display:grid;place-items:center;text-align:center}
.ring b{font-size:30px;line-height:1}.ring small{display:block;color:var(--dim);font-size:11px;letter-spacing:.06em;text-transform:uppercase}
.hero h2{margin:0 0 4px;font-size:24px}.hero p{margin:0;color:var(--dim)}
.pill{display:inline-flex;align-items:center;gap:6px;border-radius:99px;padding:2px 11px 2px 4px;font-size:12.5px;font-weight:600;border:1px solid}
.pill i{display:inline-grid;place-items:center;width:18px;height:18px;border-radius:50%;font-style:normal;font-size:11px;color:#fff}
.good{color:var(--good);border-color:var(--good)}.good i{background:var(--good)}
.note{color:var(--note);border-color:var(--note)}.note i{background:var(--note)}
.warn{color:var(--warn);border-color:var(--warn)}.warn i{background:var(--warn)}
.bad{color:var(--bad);border-color:var(--bad)}.bad i{background:var(--bad)}
.todo{display:flex;gap:14px}.todo .n{flex:none;width:28px;height:28px;border-radius:50%;display:grid;place-items:center;font-weight:700;color:#fff;background:var(--accent)}
.todo ol{margin:6px 0 0 18px;padding:0;color:var(--dim)}
.row{display:flex;gap:10px;align-items:baseline;justify-content:space-between;flex-wrap:wrap}
.cat{font-size:12px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim);margin:20px 0 8px;font-weight:700}
table{width:100%;border-collapse:collapse;font-size:14px;margin-top:8px}
th{text-align:left;color:var(--dim);font-weight:600;font-size:12px;letter-spacing:.04em;text-transform:uppercase;border-bottom:1px solid var(--line);padding:6px 8px 6px 0}
td{padding:6px 8px 6px 0;border-bottom:1px solid var(--line);vertical-align:top}
td.num,th.num{text-align:right;font-variant-numeric:tabular-nums}
code,.mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:13px}
.dim{color:var(--dim)}.small{font-size:13px}
.bar{height:8px;border-radius:99px;background:var(--line);overflow:hidden}.bar>span{display:block;height:100%;background:var(--accent)}
footer{margin-top:40px;color:var(--dim);font-size:13px;border-top:1px solid var(--line);padding-top:14px}
@media print{body{background:#fff;color:#000}.wrap{padding:0}.card{box-shadow:none}}
"#;

fn pill(s: Sev, l: Level) -> String {
    format!("<span class=\"pill {}\"><i>{}</i>{}</span>", sev_class(s), sev_glyph(s), sev_word(l, s))
}

fn levelled(c: &Check, l: Level) -> String {
    match l {
        Level::Beginner => esc(&c.b),
        Level::Intermediate => esc(&c.i),
        Level::Advanced => esc(&c.a),
    }
}

pub fn html(inp: &Input) -> String {
    let (s, l) = (inp.snap, inp.level);
    let sc = score(inp.checks);
    let w = worst(inp.checks);
    let colour = match sc { 75..=100 => "var(--good)", 55..=74 => "var(--warn)", _ => "var(--bad)" };
    let headline = match w {
        Sev::Good => "Your computer is healthy",
        Sev::Note => "Your computer is doing fine",
        Sev::Warn => "Your computer needs a little care",
        Sev::Bad => "Your computer needs attention",
    };
    let mut todo: Vec<&Check> = inp.checks.iter().filter(|c| c.sev >= Sev::Warn).collect();
    todo.sort_by(|a, b| b.sev.cmp(&a.sev));
    let now = stamp(crate::history::epoch_now());
    let mut o = String::new();
    o.push_str(&format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Nemo Monitor report - {}</title><style>{}</style></head><body><div class=\"wrap\">", esc(&s.host), CSS));
    o.push_str(&format!("<header><h1>Computer check-up</h1><div class=\"meta\"><span class=\"badge\">{}</span><span class=\"badge\">Written for: {}</span> {} &middot; {}</div></header>", esc(&s.host), l.name(), esc(&now), esc(&s.os)));

    // ---- hero
    o.push_str(&format!("<div class=\"card hero\" style=\"margin-top:22px\"><div class=\"ring\" style=\"--p:{};--c:{}\"><div><span><b>{}</b><small>of 100</small></span></div></div><div><h2>{}</h2><p>{}</p></div></div>", sc, colour, sc, headline,
        match todo.len() { 0 => "We checked speed, memory, storage, power, network and system health. Nothing needs your attention.".to_string(), 1 => "We checked everything. One thing is worth doing - it is listed first below.".to_string(), n => format!("We checked everything. {} things are worth doing - the most important come first.", n) }));

    // ---- why slow
    if let Some(y) = inp.why {
        o.push_str(&format!("<div class=\"card\"><h3>Why the computer felt slow</h3><p style=\"margin:4px 0 6px\"><b>{}</b></p><p class=\"dim\" style=\"margin:0\">{}</p></div>", esc(&y.headline), esc(match l { Level::Beginner => &y.b, Level::Intermediate => &y.i, Level::Advanced => &y.a })));
    }

    // ---- what to do
    o.push_str("<h2>What to do first</h2>");
    if todo.is_empty() {
        o.push_str("<div class=\"card\"><span class=\"pill good\"><i>&#10003;</i>Nothing to do</span> <span class=\"dim\">&nbsp;Come back any time for a fresh check-up.</span></div>");
    }
    for (i, c) in todo.iter().take(5).enumerate() {
        o.push_str(&format!("<div class=\"card todo\"><div class=\"n\">{}</div><div><div class=\"row\"><h3>{}</h3>{}</div><div class=\"dim\">{}</div>", i + 1, esc(&c.title), pill(c.sev, l), esc(&c.b)));
        if !c.steps.is_empty() {
            o.push_str("<ol>");
            for st in &c.steps {
                o.push_str(&format!("<li>{}</li>", esc(st)));
            }
            o.push_str("</ol>");
        }
        o.push_str("</div></div>");
    }

    // ---- everything checked
    o.push_str("<h2>Everything we checked</h2>");
    for cat in Cat::ALL {
        let list: Vec<&Check> = inp.checks.iter().filter(|c| c.cat == cat).collect();
        if list.is_empty() {
            continue;
        }
        o.push_str(&format!("<div class=\"cat\">{}</div>", if l == Level::Beginner { cat.plain() } else { cat.name() }));
        for c in list {
            o.push_str(&format!("<div class=\"card\"><div class=\"row\"><h3>{}</h3>{}</div><div class=\"dim\">{}</div>", esc(&c.title), pill(c.sev, l), levelled(c, l)));
            if l != Level::Beginner {
                o.push_str(&format!("<div class=\"small\" style=\"margin-top:8px\"><b>Measured:</b> {} &nbsp; <span class=\"dim\">Normal: {}</span></div>", esc(&c.measured), esc(&c.normal)));
            }
            if l == Level::Advanced && !c.evidence.is_empty() {
                o.push_str("<table><tr><th>Metric</th><th>Value</th><th>Limit</th><th>Source</th></tr>");
                for e in &c.evidence {
                    o.push_str(&format!("<tr><td>{}</td><td class=\"mono\">{}</td><td class=\"mono dim\">{}</td><td class=\"dim small\">{}</td></tr>", esc(&e.label), esc(&e.value), esc(&e.limit), esc(e.source)));
                }
                o.push_str("</table>");
            }
            if l != Level::Beginner && !c.offenders.is_empty() {
                o.push_str("<table><tr><th>Biggest contributors</th><th class=\"num\"></th></tr>");
                for (n, v) in &c.offenders {
                    o.push_str(&format!("<tr><td>{}</td><td class=\"num mono\">{}</td></tr>", esc(n), esc(v)));
                }
                o.push_str("</table>");
            }
            if !c.steps.is_empty() && c.sev >= Sev::Note {
                o.push_str("<div class=\"small dim\" style=\"margin-top:8px\"><b>What you can do:</b> ");
                o.push_str(&c.steps.iter().map(|x| esc(x)).collect::<Vec<_>>().join(" &rarr; "));
                o.push_str("</div>");
            }
            o.push_str("</div>");
        }
    }

    // ---- crashes
    if !inp.crashes.is_empty() || inp.slow.shutdown.checked {
        o.push_str("<h2>Crashes and restarts</h2>");
        if inp.slow.shutdown.checked && !inp.slow.shutdown.plain.is_empty() {
            o.push_str(&format!("<div class=\"card\"><h3>Last restart</h3><div class=\"dim\">{}</div></div>", esc(&inp.slow.shutdown.plain)));
        }
        for c in inp.crashes.iter().take(if l == Level::Beginner { 3 } else { 8 }) {
            o.push_str(&format!("<div class=\"card\"><div class=\"row\"><h3>{}</h3><span class=\"dim small\">{} &middot; {}</span></div><div class=\"dim\">{}</div>", esc(&c.headline), esc(c.kind.label()), esc(&c.when), esc(&c.plain)));
            if l == Level::Advanced {
                o.push_str("<table>");
                for (k, v) in &c.details {
                    o.push_str(&format!("<tr><td class=\"dim\" style=\"width:160px\">{}</td><td class=\"mono\">{}</td></tr>", esc(k), esc(v)));
                }
                o.push_str(&format!("<tr><td class=\"dim\">File</td><td class=\"mono\">{}</td></tr></table>", esc(&c.path)));
            }
            o.push_str("</div>");
        }
    }

    // ---- apps (technical+)
    if l != Level::Beginner {
        o.push_str("<h2>Busiest apps right now</h2><div class=\"card\"><table><tr><th>App</th><th class=\"num\">CPU</th><th class=\"num\">Memory</th>");
        if l == Level::Advanced {
            o.push_str("<th class=\"num\">PID</th><th class=\"num\">Threads</th><th class=\"num\">CPU time</th>");
        }
        o.push_str("</tr>");
        let mut v: Vec<&crate::data::ProcInfo> = s.procs.iter().collect();
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        for p in v.iter().take(8) {
            o.push_str(&format!("<tr><td>{}</td><td class=\"num mono\">{:.1}%</td><td class=\"num mono\">{}</td>", esc(&p.app), p.cpu, level::bytes(p.mem)));
            if l == Level::Advanced {
                o.push_str(&format!("<td class=\"num mono\">{}</td><td class=\"num mono\">{}</td><td class=\"num mono\">{}</td>", p.pid, p.threads, level::duration(p.cpu_time_s)));
            }
            o.push_str("</tr>");
        }
        o.push_str("</table></div>");
    }

    // ---- battery & network by app (this week)
    if !inp.usage.energy.is_empty() || !inp.usage.net.is_empty() {
        o.push_str("<h2>Which apps use the battery and the internet</h2><div class=\"card\"><div style=\"display:grid;grid-template-columns:1fr 1fr;gap:24px\">");
        let total_e: f64 = inp.usage.energy.values().sum::<f64>().max(1.0);
        let mut e: Vec<(&String, &f64)> = inp.usage.energy.iter().collect();
        e.sort_by(|a, b| b.1.total_cmp(a.1));
        o.push_str("<div><h3>Battery (share of energy used)</h3>");
        for (n, v) in e.iter().take(5) {
            let pct = *v / total_e * 100.0;
            o.push_str(&format!("<div class=\"small\" style=\"margin-top:8px\">{} <span class=\"dim\">&middot; {:.0}%</span></div><div class=\"bar\"><span style=\"width:{:.0}%\"></span></div>", esc(n), pct, pct));
        }
        o.push_str("</div><div><h3>Internet (data moved)</h3>");
        let mut n: Vec<(&String, &(u64, u64))> = inp.usage.net.iter().collect();
        n.sort_by_key(|(_, (r, t))| std::cmp::Reverse(r + t));
        o.push_str("<table>");
        for (name, (r, t)) in n.iter().take(5) {
            o.push_str(&format!("<tr><td>{}</td><td class=\"num mono\">{}</td></tr>", esc(name), level::bytes(r + t)));
        }
        o.push_str("</table></div></div><div class=\"dim small\" style=\"margin-top:10px\">Totals cover the recent days Nemo Monitor was recording.</div></div>");
    }

    // ---- storage
    o.push_str("<h2>Storage</h2><div class=\"card\"><table><tr><th>Drive</th><th class=\"num\">Free</th><th class=\"num\">Total</th><th>Used</th></tr>");
    for d in s.disks.iter().take(6) {
        let used = 100.0 - d.avail as f64 * 100.0 / d.total.max(1) as f64;
        o.push_str(&format!("<tr><td>{}</td><td class=\"num mono\">{}</td><td class=\"num mono\">{}</td><td style=\"width:30%\"><div class=\"bar\"><span style=\"width:{:.0}%\"></span></div></td></tr>", esc(&d.mount), level::bytes(d.avail), level::bytes(d.total), used));
    }
    o.push_str("</table>");
    if let Some((files, bytes, reclaim)) = inp.cleanup {
        o.push_str(&format!("<div class=\"small dim\" style=\"margin-top:10px\">Cleanup scan: {} files ({}) examined; about <b>{}</b> could be reclaimed safely.</div>", files, level::bytes(bytes), level::bytes(reclaim)));
    }
    o.push_str("</div>");

    // ---- this computer
    let hw = &inp.slow.hardware;
    o.push_str("<h2>This computer</h2><div class=\"card\"><table>");
    let mut rows: Vec<(String, String)> = vec![
        ("Model".into(), if hw.model_name.is_empty() { s.host.clone() } else { format!("{} {}", hw.model_name, if l == Level::Advanced { hw.model_id.clone() } else { String::new() }) }),
        ("Processor".into(), if hw.chip.is_empty() { s.cpu_brand.clone() } else { hw.chip.clone() }),
        ("Memory".into(), level::bytes(s.mem_total)),
        ("System".into(), s.os.clone()),
        ("Switched on for".into(), level::duration_words(s.uptime)),
    ];
    if l == Level::Advanced {
        rows.push(("Kernel".into(), s.kernel.clone()));
        rows.push(("Cores".into(), format!("{} physical / {} logical", s.physical_cores, s.cores.len())));
        rows.push(("Load average".into(), format!("{:.2} {:.2} {:.2}", s.load.0, s.load.1, s.load.2)));
        rows.push(("Processes".into(), s.procs.len().to_string()));
    }
    for (k, v) in rows {
        o.push_str(&format!("<tr><td class=\"dim\" style=\"width:170px\">{}</td><td>{}</td></tr>", esc(&k), esc(&v)));
    }
    o.push_str("</table></div>");
    o.push_str("<footer>Generated by Nemo Monitor. Readings are live from this computer and are not sent anywhere. A clean report is not a guarantee that nothing is wrong: temperatures, fan speed and detailed drive wear need administrator tools.</footer></div></body></html>");
    o
}

/// Tidy plain text for the clipboard.
pub fn text(inp: &Input) -> String {
    let (s, l) = (inp.snap, inp.level);
    let line = "=".repeat(64);
    let mut o = String::new();
    o.push_str(&format!("{}\n  COMPUTER CHECK-UP  -  {}\n  {}  |  {}\n{}\n\n", line, s.host, stamp(crate::history::epoch_now()), s.os, line));
    o.push_str(&format!("HEALTH SCORE: {}/100   ({})\n\n", score(inp.checks), match worst(inp.checks) { Sev::Good => "healthy", Sev::Note => "fine", Sev::Warn => "needs attention", Sev::Bad => "problem" }));
    if let Some(y) = inp.why {
        o.push_str(&format!("WHY IT FEELS SLOW\n  {}\n\n", y.headline));
    }
    let mut todo: Vec<&Check> = inp.checks.iter().filter(|c| c.sev >= Sev::Warn).collect();
    todo.sort_by(|a, b| b.sev.cmp(&a.sev));
    o.push_str("WHAT TO DO FIRST\n");
    if todo.is_empty() {
        o.push_str("  Nothing - all clear.\n");
    }
    for (i, c) in todo.iter().enumerate() {
        o.push_str(&format!("  {}. {}\n", i + 1, c.title));
        for st in &c.steps {
            o.push_str(&format!("       - {}\n", st));
        }
    }
    o.push_str("\nEVERYTHING CHECKED\n");
    for cat in Cat::ALL {
        let list: Vec<&Check> = inp.checks.iter().filter(|c| c.cat == cat).collect();
        if list.is_empty() {
            continue;
        }
        o.push_str(&format!("\n  {}\n  {}\n", if l == Level::Beginner { cat.plain() } else { cat.name() }, "-".repeat(40)));
        for c in list {
            let tag = match c.sev { Sev::Good => "[ OK ]", Sev::Note => "[note]", Sev::Warn => "[c_warn()]", Sev::Bad => "[FAIL]" };
            o.push_str(&format!("  {} {}\n", tag, c.title));
            if l != Level::Beginner {
                o.push_str(&format!("         measured {}  (normal: {})\n", c.measured, c.normal));
            }
            if l == Level::Advanced {
                for e in &c.evidence {
                    o.push_str(&format!("           {:<26} {:<18} limit {:<10} [{}]\n", e.label, e.value, e.limit, e.source));
                }
            }
        }
    }
    if !inp.crashes.is_empty() {
        o.push_str("\nCRASHES AND RESTARTS\n");
        if !inp.slow.shutdown.plain.is_empty() {
            o.push_str(&format!("  Last restart: {}\n", inp.slow.shutdown.plain));
        }
        for c in inp.crashes.iter().take(5) {
            o.push_str(&format!("  {} - {} ({})\n      {}\n", c.when, c.headline, c.kind.label(), c.plain));
        }
    }
    o.push_str(&format!("\n{}\nGenerated by Nemo Monitor.\n", line));
    o
}
