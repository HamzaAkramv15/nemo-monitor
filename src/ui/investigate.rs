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

/// What is being waited for: which question, and which attempt (an answer that arrives for an older attempt is thrown away, never shown).
struct Loading {
    id: &'static str,
    gen: u64,
    started: std::time::Instant,
}

/// how long the start-up measurement may take before the answer is given without it
const BOOT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Default)]
pub struct InvState {
    pub answer: Option<Answer>,
    /// the question that is waiting for a slow measurement (None: nothing is)
    loading: Option<Loading>,
    gen: u64,
    rx: Option<(u64, mpsc::Receiver<Option<String>>)>,
    /// the last start-up measurement and when it was taken (reused for a minute)
    boot_text: Option<(std::time::Instant, String)>,
    /// a sentence when the last measurement failed or took too long
    note: Option<String>,
}

fn analyze() -> Option<String> {
    use nemo_monitor_core::linux::run_with_timeout as run;
    let t = run("systemd-analyze", &[], 8)?;
    if t.trim().is_empty() {
        return None;
    }
    let mut t = t;
    t.push('\n');
    t.push_str(&run("systemd-analyze", &["blame"], 8).unwrap_or_default().lines().take(15).collect::<Vec<_>>().join("\n"));
    Some(t)
}

fn run_one(env: &Env, id: &'static str, boot: Option<&str>) -> Option<Answer> {
    let store = env.store.as_ref()?.lock().ok()?;
    let input = inv::Input { now_ms: nemo_monitor_core::metric::now_ms() as i64, store: &store, cur: &env.latest, threads: env.threads, top_cpu: env.top_cpu.clone(), top_mem: env.top_mem.clone(), analyze: boot };
    Some(inv::run(id, &input))
}

impl InvState {
    /// start an investigation. A new question replaces whatever was being waited for: the old attempt's result is ignored when it arrives.
    pub fn ask(&mut self, env: &Env, id: &'static str, ctx: &egui::Context) {
        self.gen += 1;
        self.loading = None;
        self.rx = None;
        self.note = None;
        self.answer = None;
        let fresh = self.boot_text.as_ref().filter(|(t, _)| t.elapsed().as_secs() < 60).map(|(_, s)| s.clone());
        if id == "boot" && fresh.is_none() {
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(analyze());
                c.request_repaint();
            });
            self.rx = Some((self.gen, rx));
            self.loading = Some(Loading { id: "boot", gen: self.gen, started: std::time::Instant::now() });
        } else {
            self.answer = run_one(env, id, fresh.as_deref().filter(|_| id == "boot"));
        }
    }

    /// collect a finished measurement, or give up on one that took too long or failed: in every case the question is answered (with less, and saying so)
    fn poll(&mut self, env: &Env) {
        let Some(l) = &self.loading else { return };
        let (id, gen, started) = (l.id, l.gen, l.started);
        let mut result: Option<Option<String>> = None;
        if let Some((g, rx)) = &self.rx {
            match rx.try_recv() {
                Ok(t) if *g == gen => result = Some(t),
                Ok(_) => {}
                Err(mpsc::TryRecvError::Disconnected) => result = Some(None),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if result.is_none() && started.elapsed() > BOOT_TIMEOUT {
            result = Some(None);
        }
        let Some(r) = result else { return };
        self.loading = None;
        self.rx = None;
        match r {
            Some(t) => {
                self.answer = run_one(env, id, Some(&t));
                self.boot_text = Some((std::time::Instant::now(), t));
            }
            None => {
                self.note = Some(tr("The start-up measurement did not finish, so this answer is based on what the monitor already knew.").to_string());
                self.answer = run_one(env, id, None);
            }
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

/// the investigation: a panel beside the page (below it when the window is narrow), with its own scroll, so what it explains stays visible next to it
pub fn window(ctx: &egui::Context, env: &Env, st: &mut InvState, level: Level, open: &mut bool, goto: &mut Goto) {
    st.poll(env);
    if st.loading.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    let wide = ctx.screen_rect().width() >= 900.0;
    let frame = egui::Frame::new().fill(c_sidebar()).stroke(egui::Stroke::new(1.0_f32, c_border())).inner_margin(egui::Margin::same(14));
    let mut body = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Find out why").to_uppercase()).size(20.0).family(egui::FontFamily::Name("pixel".into())).color(c_accent()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if small_btn(ui, "Close").clicked() {
                    *open = false;
                }
            });
        });
        ui.add_space(S1);
        egui::ScrollArea::vertical().id_salt("inv_scroll").auto_shrink([false, false]).show(ui, |ui| {
            // the questions: a list in the sidebar's own style, folded away once there is an answer to read
            let have = st.answer.is_some() || st.loading.is_some();
            let mut pick: Option<&'static str> = None;
            let mut list = |ui: &mut Ui, st: &InvState| {
                for (id, q) in inv::QUESTIONS {
                    let on = st.answer.as_ref().is_some_and(|a| a.id == *id) || st.loading.as_ref().is_some_and(|l| l.id == *id);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
                    if on {
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(radius().min(3)), c_accent().gamma_multiply(0.26));
                        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(2.0, rect.height())), egui::CornerRadius::ZERO, c_accent());
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(radius().min(3)), c_card());
                    }
                    let (shown, _) = (tr(q).to_string(), ());
                    ui.painter().with_clip_rect(rect).text(rect.left_center() + egui::vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, shown.clone(), egui::FontId::proportional(13.5), if on { c_text() } else { c_dim() });
                    crate::drive::reg(q, rect);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, shown.clone()));
                    crate::widgets::focus_ring(ui, &resp, rect);
                    if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        pick = Some(id);
                    }
                }
            };
            if have {
                egui::CollapsingHeader::new(RichText::new(tr("Ask something else")).color(c_dim())).id_salt("inv_questions").show(ui, |ui| list(ui, st));
            } else {
                list(ui, st);
            }
            if let Some(id) = pick {
                st.ask(env, id, ui.ctx());
            }
            ui.add_space(S2);
            if st.loading.is_some() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    dim(ui, tr("Measuring the start with systemd-analyze…"));
                });
            }
            if let Some(n) = &st.note {
                ui.add(egui::Label::new(RichText::new(n).color(c_warn())).wrap());
            }
            if let Some(a) = st.answer.clone() {
                answer(ui, &a, level, goto, open);
            } else if st.loading.is_none() && st.note.is_none() {
                dim(ui, tr("Pick a question above."));
            }
            if level != Level::Beginner {
                unusual(ui, env);
            }
        });
    };
    if wide {
        egui::SidePanel::right("investigation").resizable(true).default_width(430.0).min_width(320.0).max_width(ctx.screen_rect().width() * 0.55).frame(frame).show(ctx, |ui| body(ui));
    } else {
        egui::TopBottomPanel::bottom("investigation").resizable(true).default_height(ctx.screen_rect().height() * 0.45).min_height(160.0).frame(frame).show(ctx, |ui| body(ui));
    }
}

fn answer(ui: &mut Ui, a: &Answer, level: Level, goto: &mut Goto, open: &mut bool) {
    let (sev, word) = match a.verdict {
        Verdict::Found => (crate::diagnostics::Sev::Warn, "Found"),
        Verdict::NothingFound => (crate::diagnostics::Sev::Good, "Nothing found"),
        Verdict::CannotTell => (crate::diagnostics::Sev::Note, "Cannot tell"),
    };
    card(ui, |ui| {
    ui.horizontal(|ui| {
        status_icon(ui, sev, 26.0);
        ui.add(egui::Label::new(RichText::new(tr(a.question)).size(17.0).strong()).wrap());
    });
    ui.add_space(S1);
    ui.horizontal_wrapped(|ui| {
        status_chip(ui, sev, &tr(word));
        pill(ui, &tr(match a.confidence { Confidence::High => "sure", Confidence::Medium => "fairly sure", Confidence::Low => "not sure" }), c_info());
        if let Some(t) = a.started_ms {
            dim(ui, format!("{} {}", tr("since"), when(t)));
        }
    });
    ui.add_space(S1);
    ui.add(egui::Label::new(RichText::new(&a.summary).size(14.5)).wrap());
    let list = |ui: &mut Ui, head: &str, items: &[String]| {
        if !items.is_empty() {
            ui.add_space(S2);
            ui.separator();
            small_caps(ui, head);
            for i in items {
                ui.add(egui::Label::new(format!("•  {i}")).wrap());
            }
        }
    };
    // beginner: the answer and what to do; technical: the measurements and causes too; advanced: everything
    if !a.evidence.is_empty() && level != Level::Beginner {
        ui.add_space(S2);
        ui.separator();
        small_caps(ui, "What was measured");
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
        if primary(ui, tr(label)).clicked() {
            *goto = Some(tab);
            *open = false;
        }
    });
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

#[cfg(test)]
mod state_tests {
    use super::*;

    fn loading(st: &mut InvState, id: &'static str) -> mpsc::Sender<Option<String>> {
        let (tx, rx) = mpsc::channel();
        st.gen += 1;
        st.rx = Some((st.gen, rx));
        st.loading = Some(Loading { id, gen: st.gen, started: std::time::Instant::now() });
        tx
    }

    #[test]
    fn a_finished_measurement_clears_the_waiting_and_is_remembered() {
        let env = Env::default();
        let mut st = InvState::default();
        let tx = loading(&mut st, "boot");
        tx.send(Some("Startup finished in 5 s".into())).unwrap();
        st.poll(&env);
        assert!(st.loading.is_none() && st.rx.is_none(), "the spinner has nothing to wait for");
        assert!(st.boot_text.is_some(), "the measurement is kept for the next minute");
    }

    #[test]
    fn a_failed_measurement_ends_the_waiting_and_says_so() {
        let env = Env::default();
        let mut st = InvState::default();
        let tx = loading(&mut st, "boot");
        tx.send(None).unwrap();
        st.poll(&env);
        assert!(st.loading.is_none());
        assert!(st.note.is_some(), "the person is told the answer is based on less");
        assert!(st.boot_text.is_none(), "a failure is not remembered as a result");
    }

    #[test]
    fn a_thread_that_died_does_not_leave_the_spinner_running() {
        let env = Env::default();
        let mut st = InvState::default();
        let tx = loading(&mut st, "boot");
        drop(tx);
        st.poll(&env);
        assert!(st.loading.is_none() && st.note.is_some());
    }

    #[test]
    fn a_measurement_that_takes_too_long_is_given_up_on() {
        let env = Env::default();
        let mut st = InvState::default();
        let _tx = loading(&mut st, "boot");
        st.loading.as_mut().unwrap().started = std::time::Instant::now() - BOOT_TIMEOUT - std::time::Duration::from_secs(1);
        st.poll(&env);
        assert!(st.loading.is_none(), "the timeout ends the waiting");
        assert!(st.note.is_some());
    }

    #[test]
    fn the_result_of_an_older_question_never_overwrites_the_newer_one() {
        let env = Env::default();
        let mut st = InvState::default();
        let old = loading(&mut st, "boot");
        // another question is asked: the old attempt's channel is dropped and a new attempt is current
        let _new = loading(&mut st, "hot");
        old.send(Some("late answer".into())).ok();
        st.poll(&env);
        assert!(st.boot_text.is_none(), "the late result was not taken");
        assert_eq!(st.loading.as_ref().map(|l| l.id), Some("hot"), "the current question is still the one being waited for");
    }
}
