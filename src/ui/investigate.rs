//! Investigations ("Why is it slow?", "Why is it hot?", …): not a page, but an answer that opens where the question comes up: from the Overview and its tiles,
//! from Performance, from History. The answer shows what was found, the measurements, the likely causes, what was ruled out, what to do, how sure it is and what it
//! cannot see; at beginner level just the answer and what to do. A button takes the person to the page that shows the thing.

use std::sync::mpsc;

use eframe::egui::{self, RichText, Ui};
use nemo_monitor_core::anomaly::{self, Verdict as Av};
use nemo_monitor_core::investigate::{self as inv, Answer, Confidence, Verdict};
use nemo_monitor_core::metric::fmt;

use super::{Env, Goto};
use crate::i18n::tr;
use crate::level::Level;
use crate::state::Tab;
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct InvState {
    pub answer: Option<Answer>,
    asking: Option<&'static str>,
    boot: Option<mpsc::Receiver<String>>,
    boot_text: Option<String>,
}

fn analyze() -> String {
    let run = |args: &[&str]| std::process::Command::new("systemd-analyze").args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let mut t = run(&[]);
    t.push('\n');
    t.push_str(&run(&["blame"]).lines().take(15).collect::<Vec<_>>().join("\n"));
    t
}

fn run_one(env: &Env, id: &'static str, boot: Option<&str>) -> Option<Answer> {
    let store = env.store.as_ref()?.lock().ok()?;
    let input = inv::Input { now_ms: nemo_monitor_core::metric::now_ms() as i64, store: &store, cur: &env.latest, threads: env.threads, top_cpu: env.top_cpu.clone(), top_mem: env.top_mem.clone(), analyze: boot };
    Some(inv::run(id, &input))
}

impl InvState {
    /// start an investigation; the answer appears in the window (the start-up one waits for `systemd-analyze` in a thread)
    pub fn ask(&mut self, env: &Env, id: &'static str, ctx: &egui::Context) {
        if id == "boot" && self.boot_text.is_none() {
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(analyze());
                c.request_repaint();
            });
            self.boot = Some(rx);
            self.asking = Some("boot");
            self.answer = None;
        } else {
            self.answer = run_one(env, id, self.boot_text.as_deref());
        }
    }
}

fn when(ms: i64) -> String {
    let tm = nemo_px::time::local_tm(ms / 1000);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.year, tm.mon, tm.day, tm.hour, tm.min)
}

/// the page that shows the thing the investigation is about
fn page_for(id: &str) -> (Tab, &'static str) {
    match id {
        "hot" | "battery" => (Tab::Power, "Show me in Power & heat"),
        "memory" => (Tab::Memory, "Show me in Memory"),
        "disk" => (Tab::Storage, "Show me in Storage"),
        "boot" => (Tab::Startup, "Show me in Startup & Services"),
        "network" => (Tab::Network, "Show me in Network"),
        "crash" => (Tab::History, "Show me in History"),
        _ => (Tab::Performance, "Show me in Performance"),
    }
}

/// the investigation window; `open` is closed by its own close button
pub fn window(ctx: &egui::Context, env: &Env, st: &mut InvState, level: Level, open: &mut bool, goto: &mut Goto) {
    if let Some(rx) = &st.boot {
        if let Ok(t) = rx.try_recv() {
            st.boot_text = Some(t);
            st.boot = None;
            if st.asking == Some("boot") {
                st.answer = run_one(env, "boot", st.boot_text.as_deref());
                st.asking = None;
            }
        }
    }
    let mut w_open = *open;
    egui::Window::new(RichText::new(tr("Find out why")).strong()).open(&mut w_open).collapsible(false).resizable(true).default_width(520.0).max_width(ctx.screen_rect().width() - 40.0).max_height(ctx.screen_rect().height() - 60.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            // the other questions, so nothing that was a page before is lost
            ui.horizontal_wrapped(|ui| {
                for (id, q) in inv::QUESTIONS {
                    let on = st.answer.as_ref().is_some_and(|a| a.id == *id) || st.asking == Some(*id);
                    if toggle(ui, &tr(q), on).clicked() {
                        st.ask(env, id, ui.ctx());
                    }
                }
            });
            ui.add_space(S2);
            if st.asking.is_some() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    dim(ui, tr("Measuring the start with systemd-analyze…"));
                });
            }
            if let Some(a) = st.answer.clone() {
                answer(ui, &a, level, goto, open);
            }
            if level != Level::Beginner {
                unusual(ui, env);
            }
        });
    });
    if !w_open {
        *open = false;
    }
}

fn answer(ui: &mut Ui, a: &Answer, level: Level, goto: &mut Goto, open: &mut bool) {
    ui.label(RichText::new(tr(a.question)).size(16.0).strong());
    let (sev, word) = match a.verdict {
        Verdict::Found => (crate::diagnostics::Sev::Warn, "Found"),
        Verdict::NothingFound => (crate::diagnostics::Sev::Good, "Nothing found"),
        Verdict::CannotTell => (crate::diagnostics::Sev::Note, "Cannot tell"),
    };
    ui.horizontal(|ui| {
        status_chip(ui, sev, &tr(word));
        pill(ui, &tr(match a.confidence { Confidence::High => "sure", Confidence::Medium => "fairly sure", Confidence::Low => "not sure" }), c_info());
        if let Some(t) = a.started_ms {
            dim(ui, format!("{} {}", tr("since"), when(t)));
        }
    });
    ui.add(egui::Label::new(RichText::new(&a.summary).size(14.5)).wrap());
    let list = |ui: &mut Ui, head: &str, items: &[String]| {
        if !items.is_empty() {
            ui.add_space(S2);
            ui.label(RichText::new(tr(head)).color(c_dim()));
            for i in items {
                ui.add(egui::Label::new(format!("•  {i}")).wrap());
            }
        }
    };
    // beginner: the answer and what to do; technical: the measurements and causes too; advanced: everything
    if !a.evidence.is_empty() && level != Level::Beginner {
        ui.add_space(S2);
        ui.label(RichText::new(tr("What was measured")).color(c_dim()));
        for (k, v) in &a.evidence {
            ui.horizontal_wrapped(|ui| {
                ui.label(k);
                ui.label(mono(v.clone()));
            });
        }
    }
    list(ui, "Likely causes", &a.causes);
    if level == Level::Advanced {
        list(ui, "Ruled out", &a.ruled_out);
    }
    list(ui, "What to do", &a.actions);
    if level != Level::Beginner {
        list(ui, "What this cannot see", &a.limits);
    }
    if level == Level::Advanced {
        ui.add_space(S2);
        dim(ui, format!("investigation id: {} · verdict: {:?} · confidence: {:?}", a.id, a.verdict, a.confidence));
    }
    ui.add_space(S2);
    let (tab, label) = page_for(a.id);
    ui.horizontal_wrapped(|ui| {
        if btn(ui, tr(label)).clicked() {
            *goto = Some(tab);
            *open = false;
        }
    });
}

/// what is unusual now against what is usual at this hour (needs about a week of history)
fn unusual(ui: &mut Ui, env: &Env) {
    ui.add_space(S3);
    ui.label(RichText::new(tr("Unusual right now")).strong());
    let Some(store) = env.store.clone() else { return };
    let ids: Vec<(String, &str)> = {
        let mut v = vec![("cpu.load1".to_string(), "Load"), ("mem.used_pct".into(), "Memory in use"), ("bat.power_w".into(), "Power drawn")];
        if let Some(m) = nemo_monitor_core::collect::sensors::cpu_package(&env.latest) {
            v.push((m.id.clone(), "Processor temperature"));
        }
        v
    };
    let tz = anomaly::tz_offset_s();
    let now = nemo_monitor_core::metric::now_ms() as i64;
    let (mut any, mut lack) = (false, true);
    for (id, label) in &ids {
        let v = store.lock().map(|g| anomaly::check(&g, id, now, tz)).unwrap_or(Av::NotEnoughHistory);
        match v {
            Av::NotEnoughHistory => {}
            Av::Usual => lack = false,
            Av::Unusual(a) => {
                lack = false;
                any = true;
                let u = env.latest.iter().find(|m| &m.id == id).map(|m| m.unit).unwrap_or(nemo_monitor_core::metric::Unit::Count);
                ui.add(egui::Label::new(format!("{} {} {}: {} / {} ({:.0} min)", tr(label), tr("is"), if a.higher { tr("higher than usual") } else { tr("lower than usual") }, fmt(a.now, u), fmt(a.typical, u), a.minutes)).wrap());
            }
        }
    }
    if lack {
        dim(ui, tr("Not enough history yet to say what is usual at this hour: it needs about a week of recorded readings (History)."));
    } else if !any {
        dim(ui, tr("Nothing is unusual for this hour."));
    }
}
