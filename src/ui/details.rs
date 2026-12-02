//! Details: every reading the machine gives, grouped by what it measures, each with its value (or the reason it has none), a small history, and where it
//! comes from. This is the page that proves the monitor never shows a zero for "no reading": a missing sensor shows its dash and its reason.

use std::collections::VecDeque;

use eframe::egui::{self, RichText, Ui};
use nemo_monitor_core::metric::{Metric, State, Unit};

use super::Env;
use crate::theme::*;
use crate::widgets::*;

/// the groups, in the order they are shown: (title, id prefixes, open at first)
const GROUPS: &[(&str, &[&str], bool)] = &[
    ("Processor", &["cpu."], true),
    ("Memory", &["mem.", "swap.", "zram.", "vm."], true),
    ("Disks", &["disk."], false),
    ("Power and battery", &["bat", "ac.", "platform."], true),
    ("Graphics", &["gpu."], false),
    ("Network", &["net."], false),
    ("Temperatures", &["temp.", "thermal."], false),
    ("Fans and power sensors", &["fan.", "power."], false),
];

#[derive(Default)]
pub struct DetailState {
    /// metric ids whose history is shown
    open: std::collections::HashSet<String>,
}

fn history(env: &Env, id: &str) -> VecDeque<f32> {
    let now = nemo_monitor_core::metric::now_ms() as i64;
    let Some(s) = env.store.as_ref() else { return VecDeque::new() };
    let pts = s.lock().ok().and_then(|g| g.series(id, now - 10 * 60_000, now, 90).ok()).unwrap_or_default();
    pts.into_iter().map(|p| p.avg as f32).collect()
}

fn note_for(m: &Metric) -> Option<&'static str> {
    Some(match m.id.as_str() {
        "mem.psi.some.avg10" => nemo_monitor_core::collect::memory::pressure_words(m.value?),
        "cpu.throttle.count" => "How many times the processor slowed itself down because it got hot. A number that keeps growing means heat is a problem.",
        "cpu.turbo" => "Turbo lets a few cores run faster for a short time. It uses more power and makes more heat.",
        "bat.wear_pct" => "How much of the battery's original capacity is gone. Every battery wears; above 30 % it is noticeable.",
        "bat.runtime_min" | "bat.to_full_min" => "An estimate from the power drawn right now. It changes as soon as you do something different.",
        "gpu.dedicated" => "A laptop with two graphics chips keeps the strong one off or asleep to save the battery. That is normal.",
        "cpu.power.pkg_w" => "The processor's own power. Reading it needs permission on most systems.",
        _ => return None,
    })
}

fn row(ui: &mut Ui, env: &Env, st: &mut DetailState, m: &Metric, level: crate::level::Level) {
    use crate::level::Level;
    let numeric = m.unit != Unit::Text && m.value.is_some();
    ui.horizontal(|ui| {
        let col = match &m.state {
            State::Ok => c_text(),
            State::Stale => c_warn(),
            State::Unavailable(_) | State::Denied { .. } => c_dim(),
        };
        ui.label(RichText::new(&m.label).color(c_dim()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if numeric && level != Level::Beginner && small_btn(ui, if st.open.contains(&m.id) { "hide history" } else { "history" }).clicked() {
                if !st.open.remove(&m.id) {
                    st.open.insert(m.id.clone());
                }
            }
            ui.label(RichText::new(m.shown()).color(col).strong());
            if m.kind == nemo_monitor_core::metric::Kind::Estimated {
                pill(ui, "estimate", c_info());
            }
        });
    });
    if level == Level::Advanced {
        dim(ui, format!("{}  ·  from {}  ·  every {} s", m.id, m.source, (m.interval_ms / 1000).max(1)));
    }
    if let (State::Denied { fix, .. }, true) = (&m.state, level != Level::Beginner) {
        if !fix.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(mono(fix.clone()));
                if small_btn(ui, "Copy").clicked() {
                    ui.ctx().copy_text(fix.clone());
                }
            });
        }
    }
    // beginner: the explanation is the point; the others get it too, under the number
    if let Some(n) = note_for(m) {
        dim(ui, n);
    }
    if st.open.contains(&m.id) {
        let h = history(env, &m.id);
        if h.len() < 3 {
            dim(ui, "Not enough readings yet (they come every few seconds while the window is open).");
        } else {
            let max = h.iter().cloned().fold(0.0_f32, f32::max).max(1e-3);
            sparkline(ui, &h, c_accent(), max, 46.0);
            dim(ui, format!("last 10 minutes · highest {} · from {}", nemo_monitor_core::metric::fmt(max as f64, m.unit), m.source));
        }
    } else {
        ui.add_space(2.0);
    }
}

pub fn show(ui: &mut Ui, env: &Env, st: &mut DetailState, level: crate::level::Level) {
    use crate::level::Level;
    if env.latest.is_empty() {
        dim(ui, "Reading the machine…");
        return;
    }
    if level == Level::Beginner {
        dim(ui, "The things worth knowing, in plain words. Switch to Technical or Advanced for every reading.");
    } else {
        dim(ui, crate::i18n::trf("{} readings · the last pass took {} ms · {}", &[&env.latest.len().to_string(), &env.last_tick_ms.to_string(), crate::i18n::tr(if env.recording { "recording to the history file" } else { "history kept in memory while this window is open (turn on the history switch on the History page to keep it)" })]));
    }
    ui.add_space(S2);
    for (title, prefixes, open) in GROUPS {
        let mut rows: Vec<&Metric> = env.latest.iter().filter(|m| prefixes.iter().any(|p| m.id.starts_with(p))).collect();
        if level == Level::Beginner {
            // only what a person can act on: readings that have a value and an explanation, and no more than four per group
            rows.retain(|m| m.is_ok() && note_for(m).is_some());
            rows.truncate(4);
        }
        if rows.is_empty() {
            continue;
        }
        let gone = rows.iter().filter(|m| !m.is_ok()).count();
        let gone = if level == Level::Beginner { 0 } else { gone };
        let head = if gone > 0 { format!("{title} · {} readings · {gone} without a value", rows.len()) } else { format!("{title} · {} readings", rows.len()) };
        egui::CollapsingHeader::new(RichText::new(head).size(14.0)).id_salt(("details", *title)).default_open(*open).show(ui, |ui| {
            card(ui, |ui| {
                for m in rows {
                    row(ui, env, st, m, level);
                }
            });
        });
        ui.add_space(S2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_prefix_group_is_shown_and_no_reading_is_left_out() {
        // a reading with an id that no group claims would never be seen: the prefixes cover every collector's ids
        let ids = ["cpu.freq.mhz", "mem.used_pct", "swap.used", "zram.ratio", "vm.oom_kill", "disk.nvme0n1.util_pct", "bat.percent", "bat.power_w", "ac.online", "platform.profile", "gpu.dedicated", "net.wlan0.errors", "temp.coretemp.core_0", "thermal.acpitz", "fan.asus.cpu_fan", "power.bat0.power1"];
        for id in ids {
            assert!(GROUPS.iter().any(|(_, p, _)| p.iter().any(|x| id.starts_with(x))), "{id} belongs to no group");
        }
    }

    #[test]
    fn notes_exist_for_the_readings_a_person_cannot_judge_alone() {
        let m = Metric::ok("mem.psi.some.avg10", "waiting", 25.0, Unit::Percent, "t", 1);
        assert!(note_for(&m).unwrap().contains("often wait"));
        assert!(note_for(&Metric::ok("cpu.load1", "l", 1.0, Unit::Count, "t", 1)).is_none());
        assert!(note_for(&Metric::word("gpu.dedicated", "d", "off", "t", 1)).unwrap().contains("normal"));
    }
}
