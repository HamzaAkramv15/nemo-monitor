//! Investigate: ask a question and get an answer that shows its work: what was found, the measurements, when it started, the likely causes, what was ruled out,
//! what to do, how sure it is and what it cannot see. "Nothing found" and "cannot tell" are answers. Under it: what is unusual right now compared with what is usual
//! at this hour (only when there is a week of history to compare with).

use std::sync::mpsc;

use eframe::egui::{RichText, Ui};
use nemo_monitor_core::anomaly::{self, Verdict as Av};
use nemo_monitor_core::investigate::{self as inv, Answer, Confidence, Verdict};
use nemo_monitor_core::metric::fmt;

use super::Env;
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct InvState {
    answer: Option<Answer>,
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

fn ask(env: &Env, id: &'static str, boot: Option<&str>) -> Option<Answer> {
    let store = env.store.as_ref()?.lock().ok()?;
    let input = inv::Input { now_ms: nemo_monitor_core::metric::now_ms() as i64, store: &store, cur: &env.latest, threads: env.threads, top_cpu: env.top_cpu.clone(), top_mem: env.top_mem.clone(), analyze: boot };
    Some(inv::run(id, &input))
}

fn when(ms: i64) -> String {
    let tm = nemo_px::time::local_tm(ms / 1000);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.year, tm.mon, tm.day, tm.hour, tm.min)
}

pub fn show(ui: &mut Ui, env: &Env, st: &mut InvState, ctx: &eframe::egui::Context, level: crate::level::Level) {
    use crate::level::Level;
    // an answer waiting for `systemd-analyze`
    if let Some(rx) = &st.boot {
        if let Ok(t) = rx.try_recv() {
            st.boot_text = Some(t);
            st.boot = None;
            if st.asking == Some("boot") {
                st.answer = ask(env, "boot", st.boot_text.as_deref());
                st.asking = None;
            }
        }
    }
    card(ui, |ui| {
        ui.label(RichText::new("What do you want to know?").size(15.0).strong());
        ui.horizontal_wrapped(|ui| {
            for (id, q) in inv::QUESTIONS {
                let on = st.answer.as_ref().is_some_and(|a| a.id == *id);
                if toggle(ui, q, on).clicked() {
                    if *id == "boot" && st.boot_text.is_none() {
                        let (tx, rx) = mpsc::channel();
                        let c = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(analyze());
                            c.request_repaint();
                        });
                        st.boot = Some(rx);
                        st.asking = Some("boot");
                        st.answer = None;
                    } else {
                        st.answer = ask(env, id, st.boot_text.as_deref());
                    }
                }
            }
        });
    });
    ui.add_space(S3);
    if st.asking.is_some() {
        ui.horizontal(|ui| {
            ui.add(eframe::egui::Spinner::new().size(14.0));
            dim(ui, "Measuring the start with systemd-analyze…");
        });
    }
    if let Some(a) = st.answer.clone() {
        card(ui, |ui| {
            ui.label(RichText::new(a.question).size(15.0).strong());
            let (sev, word) = match a.verdict {
                Verdict::Found => (crate::diagnostics::Sev::Warn, "Found"),
                Verdict::NothingFound => (crate::diagnostics::Sev::Good, "Nothing found"),
                Verdict::CannotTell => (crate::diagnostics::Sev::Note, "Cannot tell"),
            };
            ui.horizontal(|ui| {
                status_chip(ui, sev, word);
                ui.label(RichText::new(&a.summary).size(14.5));
            });
            ui.horizontal(|ui| {
                pill(ui, match a.confidence { Confidence::High => "sure", Confidence::Medium => "fairly sure", Confidence::Low => "not sure" }, c_info());
                if let Some(t) = a.started_ms {
                    dim(ui, format!("since {}", when(t)));
                }
            });
            let list = |ui: &mut Ui, head: &str, items: &[String]| {
                if !items.is_empty() {
                    ui.add_space(S2);
                    ui.label(RichText::new(head).color(c_dim()));
                    for i in items {
                        ui.label(format!("•  {i}"));
                    }
                }
            };
            // beginner: the answer and what to do; technical: the measurements and causes too; advanced: everything, including what was ruled out and the limits
            if !a.evidence.is_empty() && level != Level::Beginner {
                ui.add_space(S2);
                ui.label(RichText::new("What was measured").color(c_dim()));
                for (k, v) in &a.evidence {
                    ui.horizontal(|ui| {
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
        });
        ui.add_space(S3);
    }
    // what is unusual now, against the usual at this hour (not for beginners: it needs a week of history and is a technical comparison)
    if level == Level::Beginner {
        return;
    }
    section(ui, crate::icons::Icon::Details, "Unusual right now");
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
    let mut any = false;
    let mut lack = true;
    card(ui, |ui| {
        for (id, label) in &ids {
            let v = store.lock().map(|g| anomaly::check(&g, id, now, tz)).unwrap_or(Av::NotEnoughHistory);
            match v {
                Av::NotEnoughHistory => {}
                Av::Usual => lack = false,
                Av::Unusual(a) => {
                    lack = false;
                    any = true;
                    let u = env.latest.iter().find(|m| &m.id == id).map(|m| m.unit).unwrap_or(nemo_monitor_core::metric::Unit::Count);
                    ui.label(format!("{label} is {} than usual: {} now, {} is usual at this hour (for {:.0} minutes).", if a.higher { "higher" } else { "lower" }, fmt(a.now, u), fmt(a.typical, u), a.minutes));
                }
            }
        }
        if lack {
            dim(ui, "Not enough history yet to say what is usual at this hour: it needs about a week of readings (Settings → record history).");
        } else if !any {
            dim(ui, "Nothing is unusual for this hour.");
        }
    });
}
