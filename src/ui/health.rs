//! Health: how the desktop is doing, as the desktop itself says it (`nemo-shell health | doctor | resilience --json`). What is wrong and why and
//! what to do; the checks of `nemo doctor` as checklists; how the shell has been holding up (exits, panics, safe mode, config snapshots with a
//! guarded restore); and one button that makes the problem report. Nothing here evaluates anything: it asks the shell and shows the answer, and says
//! plainly when it could not ask.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, RichText, Ui};

use crate::diagnostics::Sev;
use crate::icons::Icon;
use crate::nemo::{self, Fetched, Problem, Sev as HSev, St};
use crate::theme::*;
use crate::widgets::*;

/// how often the answer is asked for again while the monitor is open
pub const EVERY: Duration = Duration::from_secs(300);

impl HealthState {
    /// when the answer in `got` was asked for (a stable stamp, so a caller can tell a new answer from the one it has seen)
    pub fn asked_at(&self) -> Instant {
        self.asked.unwrap_or_else(Instant::now)
    }
}

#[derive(Default)]
pub struct HealthState {
    rx: Option<mpsc::Receiver<Fetched>>,
    pub got: Option<Fetched>,
    asked: Option<Instant>,
    /// finding id → unix time until which it is hidden (snoozed for a day)
    snooze: HashMap<String, u64>,
    snooze_loaded: bool,
    /// a restore waiting for the person's yes: the snapshot number
    confirm: Option<u32>,
    /// what the last action said (restore, report)
    msg: Option<(String, bool)>,
    job: Option<mpsc::Receiver<(String, bool)>>,
    report_path: Option<String>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn when(t: u64) -> String {
    if t == 0 {
        return "—".into();
    }
    let tm = nemo_px::time::local_tm(t as i64);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.year, tm.mon, tm.day, tm.hour, tm.min)
}

fn snooze_file() -> std::path::PathBuf {
    nemo_px::paths::home().join(".local/state/nemo-monitor/health-snooze.json")
}

pub fn sev(s: HSev) -> Sev {
    match s {
        HSev::Info => Sev::Note,
        HSev::Warning => Sev::Warn,
        HSev::Error => Sev::Bad,
    }
}

pub fn st(s: St) -> Sev {
    match s {
        St::Ok => Sev::Good,
        St::Note => Sev::Note,
        St::Warn => Sev::Warn,
        St::Bad => Sev::Bad,
    }
}

/// the sentence on top, and the severity it has: from the answer, or from the failure to get one
pub fn headline(f: Option<&Fetched>, hidden: usize) -> (Sev, String) {
    let Some(f) = f else { return (Sev::Note, "Asking the desktop how it is doing…".into()) };
    match &f.health {
        Err(p) => (Sev::Note, p.say()),
        Ok(h) => {
            let shown = h.findings.len().saturating_sub(hidden);
            match (nemo::worst(h), shown) {
                (None, _) | (_, 0) if h.findings.is_empty() => (Sev::Good, "Everything is fine: the desktop has nothing to report.".into()),
                (_, 0) => (Sev::Good, format!("Nothing new: {hidden} snoozed.")),
                (w, n) => {
                    let worst = w.map(sev).unwrap_or(Sev::Note);
                    // name what they are: a count alone tells nothing
                    let names: Vec<&str> = h.findings.iter().take(2).map(|x| x.what.as_str()).collect();
                    let more = if n > 2 { format!(" and {} more", n - 2) } else { String::new() };
                    (worst, format!("{n} thing{} to look at: {}{}.", if n == 1 { "" } else { "s" }, names.join("; "), more))
                }
            }
        }
    }
}

impl HealthState {
    fn load_snooze(&mut self) {
        if self.snooze_loaded {
            return;
        }
        self.snooze_loaded = true;
        if let Ok(t) = std::fs::read_to_string(snooze_file()) {
            if let Ok(m) = serde_json::from_str::<HashMap<String, u64>>(&t) {
                let n = now();
                self.snooze = m.into_iter().filter(|(_, until)| *until > n).collect();
            }
        }
    }

    fn save_snooze(&self) {
        if let Some(d) = snooze_file().parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(snooze_file(), serde_json::to_string(&self.snooze).unwrap_or_default());
    }

    pub fn hidden(&self) -> usize {
        let n = now();
        self.got.as_ref().and_then(|f| f.health.as_ref().ok()).map(|h| h.findings.iter().filter(|x| self.snooze.get(&x.id).is_some_and(|u| *u > n)).count()).unwrap_or(0)
    }

    /// ask again when it is time (or when `force`): in a thread, the answer comes back through a channel
    pub fn tick(&mut self, ctx: &egui::Context, force: bool) {
        self.load_snooze();
        if let Some(rx) = &self.rx {
            if let Ok(f) = rx.try_recv() {
                self.got = Some(f);
                self.rx = None;
            }
        }
        if let Some(rx) = &self.job {
            if let Ok(m) = rx.try_recv() {
                if m.1 && self.confirm.is_none() {
                    // an action that worked changes what the shell says: ask again
                    self.asked = None;
                }
                self.msg = Some(m);
                self.job = None;
            }
        }
        let due = self.asked.is_none_or(|t| t.elapsed() > EVERY);
        if self.rx.is_none() && (due || force) {
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(nemo::fetch());
                c.request_repaint();
            });
            self.rx = Some(rx);
            self.asked = Some(Instant::now());
        }
    }

    fn job(&mut self, ctx: &egui::Context, f: impl FnOnce() -> (String, bool) + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            c.request_repaint();
        });
        self.job = Some(rx);
        self.msg = None;
    }
}

/// the doctor's own rows (what is wrong, in its words) that belong to a finding: the section whose title shares a word with it, only the rows that are not fine
fn doctor_rows<'a>(f: &'a Fetched, fi: &nemo::Finding) -> Vec<&'a nemo::Row> {
    let Ok(d) = &f.doctor else { return vec![] };
    // the doctor's sections are named after what they check; a finding's id says which one it is about (a few ids have more than one name)
    let id = fi.id.to_lowercase();
    let names: Vec<&str> = match id.as_str() {
        "gpu" | "graphics" | "games" => vec!["graphics", "games", "gpu"],
        "units" => vec!["services", "units"],
        "versions" => vec!["versions", "programs", "nemo"],
        other => vec![other],
    };
    d.sections.iter().filter(|sec| { let t = sec.title.to_lowercase(); names.iter().any(|n| t.contains(n)) }).flat_map(|sec| sec.rows.iter()).filter(|r| r.st != St::Ok).collect()
}

fn copy_btn(ui: &mut Ui, text: &str) {
    if small_btn(ui, "Copy").on_hover_text(crate::i18n::tr("Copy the command")).clicked() {
        ui.ctx().copy_text(text.to_string());
    }
}

pub fn show(ui: &mut Ui, s: &mut HealthState, level: crate::level::Level) {
    use crate::level::Level;
    let ctx = ui.ctx().clone();
    let (worst, line) = headline(s.got.as_ref(), s.hidden());
    // ── the answer in one sentence
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            status_chip(ui, worst, match worst {
                Sev::Good => "Good",
                Sev::Note => "Note",
                Sev::Warn => "Attention",
                Sev::Bad => "Problem",
            });
            ui.add(egui::Label::new(RichText::new(&line).size(16.0)).wrap());
        });
        ui.horizontal(|ui| {
            if let (Some(f), true) = (&s.got, level != Level::Beginner) {
                let at = f.health.as_ref().map(|h| h.at).unwrap_or(0);
                dim(ui, format!("asked {} · took {} ms", when(at), f.took_ms));
            }
            if s.rx.is_some() {
                ui.add(egui::Spinner::new().size(14.0));
            } else if small_btn(ui, "Check again").clicked() {
                s.asked = None;
            }
        });
    });
    ui.add_space(S3);
    if let Some((m, ok)) = &s.msg {
        card(ui, |ui| {
            ui.label(RichText::new(m).color(if *ok { c_good() } else { c_bad() }));
        });
        ui.add_space(S3);
    }
    let Some(f) = s.got.clone() else { return };
    // ── findings
    if let Ok(h) = &f.health {
        let n = now();
        let mut snooze: Option<String> = None;
        for fi in h.findings.iter().filter(|x| !s.snooze.get(&x.id).is_some_and(|u| *u > n)) {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    status_icon(ui, sev(fi.sev), 18.0);
                    ui.label(RichText::new(&fi.what).size(15.0).strong());
                });
                if !fi.why.is_empty() && level != Level::Beginner {
                    ui.label(RichText::new(&fi.why).color(c_dim()));
                }
                // what the desktop's doctor actually found, in its words: the person should not have to open a terminal to learn what is wrong
                let rows = doctor_rows(&f, fi);
                if !rows.is_empty() {
                    ui.add_space(S1);
                    ui.label(RichText::new(crate::i18n::tr("What was found")).color(c_dim()));
                    for r in rows.iter().take(if level == Level::Beginner { 3 } else { 12 }) {
                        ui.horizontal_wrapped(|ui| {
                            status_icon(ui, st(r.st), 14.0);
                            if level != Level::Beginner {
                                ui.label(mono(r.name.clone()));
                            }
                            ui.add(egui::Label::new(RichText::new(&r.detail).color(c_text())).wrap());
                        });
                    }
                }
                if !fi.fix.is_empty() {
                    inset(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(crate::i18n::tr(if level == Level::Beginner { "How to fix it (paste into a terminal):" } else { "What to do:" })).color(c_dim()));
                            ui.add(egui::Label::new(mono(fi.fix.clone())).wrap());
                        });
                        ui.horizontal(|ui| {
                            copy_btn(ui, &fi.fix);
                        });
                    });
                }
                ui.horizontal(|ui| {
                    if small_btn(ui, "Hide for a day").clicked() {
                        snooze = Some(fi.id.clone());
                    }
                    if level == Level::Advanced {
                        dim(ui, format!("id: {}", fi.id));
                    }
                });
            });
            ui.add_space(S2);
        }
        if let Some(id) = snooze {
            s.snooze.insert(id, n + 86_400);
            s.save_snooze();
        }
        if s.hidden() > 0 {
            ui.horizontal(|ui| {
                dim(ui, format!("{} hidden for a day", s.hidden()));
                if small_btn(ui, "Show them").clicked() {
                    s.snooze.clear();
                    s.save_snooze();
                }
            });
        }
        ui.add_space(S3);
    }
    // ── the desktop's checks
    if level == Level::Beginner {
        // the findings above already say what is wrong; the doctor's long checklist is for the other two levels
        return;
    }
    section(ui, Icon::Diagnostics, "Checks");
    match &f.doctor {
        Err(p) => problem(ui, p),
        Ok(d) => {
            for sec in &d.sections {
                let bad = sec.rows.iter().filter(|r| matches!(r.st, St::Bad | St::Warn)).count();
                let head = if bad > 0 { format!("{} · {bad} to look at", sec.title) } else { sec.title.clone() };
                egui::CollapsingHeader::new(RichText::new(head).size(14.0)).id_salt(("doctor", &sec.title)).default_open(bad > 0 || level == Level::Advanced).show(ui, |ui| {
                    for r in &sec.rows {
                        ui.horizontal_wrapped(|ui| {
                            status_icon(ui, st(r.st), 14.0);
                            ui.label(mono(r.name.clone()));
                            ui.label(RichText::new(&r.detail).color(c_dim()));
                            if level == Level::Advanced {
                                dim(ui, format!("[{}]", match r.st { St::Ok => "ok", St::Note => "note", St::Warn => "warn", St::Bad => "bad" }));
                            }
                        });
                        if !r.fix.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.label(mono(r.fix.clone()));
                                copy_btn(ui, &r.fix);
                            });
                        }
                    }
                });
            }
        }
    }
    ui.add_space(S3);
    // ── how the desktop has been holding up
    section(ui, Icon::History, "How the desktop has been holding up");
    match &f.resilience {
        Err(p) => problem(ui, p),
        Ok(r) => {
            card(ui, |ui| {
                kv_grid(
                    ui,
                    "res-grid",
                    &[
                        ("safe mode", if r.safe_mode { "ON: your scripts are left out until a start after no crashes".to_string() } else { "off".to_string() }),
                        ("last start", r.startup_ms.map(|m| format!("ready in {m} ms")).unwrap_or_else(|| "not recorded yet".into())),
                        ("systemd unit", r.session_units.clone()),
                        ("bad exits (of the last 50)", r.exits.iter().filter(|e| e.code != 0).count().to_string()),
                        ("last-good config", if r.last_good { "kept".into() } else { "none yet".into() }),
                    ],
                );
                if !r.broken_files.is_empty() {
                    ui.add_space(S2);
                    ui.label(RichText::new(crate::i18n::tr("A settings file could not be read and was kept aside:")).color(c_warn()));
                    for b in &r.broken_files {
                        ui.label(mono(b.clone()));
                    }
                }
            });
            if !r.exits.iter().all(|e| e.code == 0) || !r.panics.is_empty() {
                ui.add_space(S2);
                card(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::tr("Recent exits and panics")).strong());
                    for e in r.exits.iter().filter(|e| e.code != 0).take(8) {
                        ui.horizontal(|ui| {
                            status_icon(ui, Sev::Bad, 14.0);
                            ui.label(mono(when(e.at)));
                            ui.label(format!("the shell ended with status {}", e.code));
                        });
                    }
                    for p in r.panics.iter().take(5) {
                        ui.horizontal_wrapped(|ui| {
                            status_icon(ui, Sev::Bad, 14.0);
                            ui.label(mono(when(p.at)));
                            ui.label(RichText::new(&p.message).color(c_dim()));
                        });
                    }
                });
            }
            ui.add_space(S2);
            card(ui, |ui| {
                ui.label(RichText::new(crate::i18n::tr("Settings snapshots")).strong());
                dim(ui, "The shell keeps a copy of your settings before it changes them. Going back saves the current ones first.");
                if r.snapshots.is_empty() {
                    dim(ui, "No snapshots yet.");
                }
                let mut restore: Option<u32> = None;
                for sn in r.snapshots.iter().take(10) {
                    ui.horizontal(|ui| {
                        ui.label(mono(format!("{:>2}", sn.n)));
                        ui.label(when(sn.at));
                        dim(ui, sn.reason.clone());
                        if small_btn(ui, "Go back to this").clicked() {
                            restore = Some(sn.n);
                        }
                    });
                }
                if let Some(n) = restore {
                    s.confirm = Some(n);
                }
                if let Some(n) = s.confirm {
                    inset(ui, |ui| {
                        let what = r.snapshots.iter().find(|x| x.n == n).map(|x| format!("{} ({})", when(x.at), x.reason)).unwrap_or_default();
                        ui.label(RichText::new(format!("Go back to the settings of {what}?")).strong());
                        dim(ui, "Your current settings are saved as a snapshot first, so this can be undone. The shell reloads at once.");
                        ui.horizontal(|ui| {
                            if danger(ui, "Go back").clicked() {
                                s.confirm = None;
                                s.job(&ctx, move || restore_snapshot(n));
                            }
                            if btn(ui, "Cancel").clicked() {
                                s.confirm = None;
                            }
                        });
                    });
                }
            });
        }
    }
    ui.add_space(S3);
    // ── the problem report
    section(ui, Icon::System, "Report a problem");
    card(ui, |ui| {
        dim(ui, "Makes one archive with versions, the checks above, the journal of this boot and your settings, with passwords, tokens, your home path and your name removed.");
        ui.horizontal(|ui| {
            if s.job.is_some() {
                ui.add(egui::Spinner::new().size(14.0));
            } else if btn(ui, "Make the report").clicked() {
                let out = nemo_px::paths::home().join(format!("nemo-report-{}.tar.gz", now()));
                s.report_path = Some(out.display().to_string());
                s.job(&ctx, move || make_report(out));
            }
            if let Some(p) = &s.report_path {
                ui.label(mono(p.clone()));
                if small_btn(ui, "Copy path").clicked() {
                    ui.ctx().copy_text(p.clone());
                }
            }
        });
    });
    ui.add_space(vec2(0.0, 12.0).y);
}

fn problem(ui: &mut Ui, p: &Problem) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            status_icon(ui, Sev::Note, 16.0);
            ui.label(RichText::new(p.say()).color(c_dim()));
        });
    });
}

fn restore_snapshot(n: u32) -> (String, bool) {
    match nemo::run_cli(&["config", "restore", &n.to_string()], Duration::from_secs(30)) {
        Ok(t) => (t.lines().next().unwrap_or("Done.").to_string(), true),
        Err(p) => (p.say(), false),
    }
}

fn make_report(out: std::path::PathBuf) -> (String, bool) {
    let o = out.display().to_string();
    match nemo::run_cli(&["report", "-o", &o], Duration::from_secs(120)) {
        Ok(_) if out.exists() => (format!("The report is in {o}"), true),
        Ok(t) => (t.lines().last().unwrap_or("No report was made.").to_string(), false),
        Err(p) => (p.say(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nemo::{Doctor, Finding, Health, Resilience};

    fn fetched(findings: Vec<Finding>) -> Fetched {
        Fetched {
            health: Ok(Health { at: 1, findings }),
            doctor: Ok(Doctor { at: 1, problems: 0, sections: vec![] }),
            resilience: Ok(Resilience { at: 1, safe_mode: false, startup_ms: None, exits: vec![], panics: vec![], snapshots: vec![], last_good: false, broken_files: vec![], session_units: String::new() }),
            took_ms: 5,
        }
    }
    fn f(id: &str, s: HSev) -> Finding {
        Finding { id: id.into(), sev: s, what: id.into(), why: String::new(), fix: String::new() }
    }

    #[test]
    fn the_headline_says_good_only_when_there_is_nothing_and_counts_otherwise() {
        assert_eq!(headline(None, 0).0, Sev::Note, "no answer yet is not good");
        assert_eq!(headline(Some(&fetched(vec![])), 0).0, Sev::Good);
        let (s, t) = headline(Some(&fetched(vec![f("a", HSev::Info), f("b", HSev::Error)])), 0);
        assert_eq!(s, Sev::Bad, "the worst finding sets the colour");
        assert!(t.starts_with("2 things"), "{t}");
        assert!(headline(Some(&fetched(vec![f("a", HSev::Warning)])), 0).1.starts_with("1 thing to"), "singular");
        // all of them snoozed: good, and it says that some are hidden
        let (s, t) = headline(Some(&fetched(vec![f("a", HSev::Warning)])), 1);
        assert_eq!(s, Sev::Good);
        assert!(t.contains("1 snoozed"), "{t}");
    }

    #[test]
    fn a_failed_question_is_a_note_with_the_reason_never_a_good() {
        let mut x = fetched(vec![]);
        x.health = Err(Problem::NoNemo);
        let (s, t) = headline(Some(&x), 0);
        assert_eq!(s, Sev::Note);
        assert!(t.contains("no Nemo shell"));
        x.health = Err(Problem::Newer(2));
        assert!(headline(Some(&x), 0).1.contains("update Nemo Monitor"));
    }

    #[test]
    fn severities_map_to_the_monitors_own() {
        assert_eq!((sev(HSev::Info), sev(HSev::Warning), sev(HSev::Error)), (Sev::Note, Sev::Warn, Sev::Bad));
        assert_eq!((st(St::Ok), st(St::Note), st(St::Warn), st(St::Bad)), (Sev::Good, Sev::Note, Sev::Warn, Sev::Bad));
    }

    #[test]
    fn times_are_shown_as_dates_and_zero_as_a_dash() {
        assert_eq!(when(0), "—");
        assert!(when(1_796_225_382).starts_with("2026-12-02"), "{}", when(1_796_225_382));
    }
}
