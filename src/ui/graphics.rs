//! Graphics, a tab of Performance: every graphics device on this computer, what kind it is (the chip inside the processor or a separate card), what state it is
//! in, and the readings the driver gives. A hybrid laptop keeps its strong card asleep or switched off to save the battery: that is shown as a normal state in words,
//! never as an error, and a sleeping card is not woken just to read it. A reading the driver does not give is said once, neutrally; no zeros stand in for it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use eframe::egui::{RichText, Ui};
use nemo_monitor_core::collect::gpu::{self, Info, Kind};
use nemo_monitor_core::metric::{self, Metric, Unit};

use super::{Ctx, Goto};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::level::Level;
use crate::theme::*;
use crate::widgets::*;

/// the devices change rarely and the name lookup reads a large file: ask again every ten seconds, not every frame
fn devices() -> Vec<Info> {
    static CACHE: Mutex<Option<(Instant, Vec<Info>)>> = Mutex::new(None);
    let mut g = CACHE.lock().unwrap();
    if let Some((t, v)) = g.as_ref() {
        if t.elapsed() < Duration::from_secs(10) {
            return v.clone();
        }
    }
    let fs = metric::Fs::real();
    let ids = fs.read("usr/share/hwdata/pci.ids").or_else(|_| fs.read("usr/share/misc/pci.ids")).unwrap_or_default();
    let v = gpu::describe(&fs, &ids);
    *g = Some((Instant::now(), v.clone()));
    v
}

fn find<'a>(all: &'a [Metric], id: &str, what: &str) -> Option<&'a Metric> {
    let want = format!("{id}.{what}");
    all.iter().find(|m| m.id == want)
}

/// the sentence about the device's state, in words a person uses
pub fn state_words(i: &Info, firmware_off: bool) -> (&'static str, bool) {
    match (i.kind, i.awake, i.driver.is_some()) {
        (_, _, false) => ("No driver is using this graphics chip, so the system cannot read or use it.", false),
        (Kind::Dedicated, Some(false), _) => ("Asleep to save the battery. It wakes by itself when a program needs it. This is normal, and it is not woken just to read it.", true),
        (Kind::Dedicated, _, _) if firmware_off => ("Switched off by the laptop's firmware.", true),
        (Kind::Dedicated, _, _) => ("Awake and available.", true),
        (Kind::Integrated, _, _) => ("The graphics built into the processor. It is always on.", true),
    }
}

pub fn show(ui: &mut Ui, c: &Ctx, goto: &mut Goto) {
    let level = c.level;
    let devs = devices();
    let all = &c.env.latest;
    let firmware_off = all.iter().any(|m| m.id == "gpu.dedicated" && m.text.as_deref().is_some_and(|t| t.contains("switched off by the laptop's firmware")));
    if devs.is_empty() {
        card(ui, |ui| {
            section(ui, Icon::Cpu, &tr("Graphics"));
            ui.add(eframe::egui::Label::new(tr("No graphics device was found on the PCI bus. This computer may use a framebuffer or a virtual display.")).wrap());
        });
        return;
    }
    // a hybrid laptop whose strong card is off: say so first, so nobody goes looking for it
    if firmware_off && !devs.iter().any(|d| d.kind == Kind::Dedicated) {
        card(ui, |ui| {
            section(ui, Icon::Battery, &tr("Dedicated graphics card"));
            ui.add(eframe::egui::Label::new(tr("Switched off by the laptop's firmware (an Eco or power-saving graphics mode). That is normal: it saves battery, and it is not a fault. Programs use the graphics built into the processor.")).wrap());
        });
        ui.add_space(S3);
    }
    for d in &devs {
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                section(ui, Icon::Cpu, &d.name);
                pill(ui, &tr(if d.kind == Kind::Integrated { "built into the processor" } else { "separate card" }), c_info());
                if let Some(a) = d.awake {
                    pill(ui, &tr(if a { "awake" } else { "asleep" }), if a { c_good() } else { c_dim() });
                }
            });
            let (words, _ok) = state_words(d, firmware_off);
            ui.add(eframe::egui::Label::new(RichText::new(tr(words)).color(c_dim())).wrap());
            ui.add_space(S2);
            let m = |w: &str| find(all, &d.id, w).filter(|m| m.is_ok());
            let busy = m("busy_pct");
            let (vu, vt) = (m("vram_used"), m("vram_total"));
            let temp = m("temp");
            let (fc, fm) = (m("freq_act_mhz").or(m("freq_mhz")), m("freq_max_mhz"));
            let power = m("power_w");
            let have_any = busy.is_some() || vu.is_some() || temp.is_some() || fc.is_some() || power.is_some();
            if let Some(b) = busy {
                let v = b.value.unwrap_or(0.0) as f32;
                let est = b.kind == nemo_monitor_core::metric::Kind::Estimated;
                ui.label(RichText::new(tr(if est { if level == Level::Beginner { "How busy it is (estimate)" } else { "Load (estimated from idle time)" } } else if level == Level::Beginner { "How busy it is" } else { "Load" })).color(c_dim()));
                bar(ui, v / 100.0, load_color(v, 60.0, 85.0), 8.0);
                ui.label(mono(format!("{v:.0} %")));
                if est && level != Level::Beginner {
                    dim(ui, tr("Intel does not give the engine's load without special privileges. This is 100 % minus the time the engine spent in its deepest idle state, so it is a good guide, not an exact figure."));
                }
            }
            if let (Some(u), Some(t)) = (vu, vt) {
                let (uu, tt) = (u.value.unwrap_or(0.0), t.value.unwrap_or(1.0));
                if level != Level::Beginner {
                    ui.add_space(S1);
                    ui.label(RichText::new(tr("Video memory")).color(c_dim()));
                    bar(ui, (uu / tt.max(1.0)) as f32, c_accent(), 8.0);
                    ui.label(mono(format!("{} of {}", metric::bytes(uu), metric::bytes(tt))));
                }
            }
            if let Some(t) = temp {
                kv(ui, &tr("Temperature"), &t.shown());
            }
            if let Some(f) = fc {
                let fmx = fm.and_then(|x| x.value);
                kv(ui, &tr(if level == Level::Beginner { "Speed" } else { "Clock" }), &match fmx {
                    Some(mx) if level != Level::Beginner => format!("{} (up to {})", f.shown(), metric::fmt(mx, Unit::Megahertz)),
                    _ => f.shown(),
                });
            }
            if let Some(p) = power {
                if level != Level::Beginner {
                    kv(ui, &tr("Power"), &p.shown());
                }
            }
            if !have_any {
                // neutral, once, with the reason that applies
                let why = match (d.awake, d.vendor) {
                    (Some(false), _) => "No readings while it sleeps: reading it would wake it and cost battery.",
                    (_, "intel") => "The Intel driver gives the clock but no load figure that can be read without extra permission.",
                    (_, "nvidia") => "Readings come from nvidia-smi, which is not installed or did not answer.",
                    _ => "The driver does not give readings this monitor can use.",
                };
                dim(ui, tr(why));
            } else if busy.is_none() && d.vendor == "intel" {
                dim(ui, tr("The load appears after a few seconds: it is measured as a difference between two readings."));
            }
            if level != Level::Beginner {
                ui.add_space(S1);
                dim(ui, format!("{}{}", d.id.trim_start_matches("gpu."), d.driver.as_ref().map(|x| format!(" · driver {x}")).unwrap_or_default()));
            }
            if level == Level::Advanced {
                for r in all.iter().filter(|r| r.id.starts_with(&d.id) && r.id != format!("{}.awake", d.id)) {
                    ui.horizontal(|ui| {
                        ui.label(mono(format!("{} · {}", r.id, r.source)));
                        ui.label(r.shown());
                    });
                }
            }
        });
        ui.add_space(S3);
    }
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Heat, battery and what keeps the processor busy:"));
            if small_btn(ui, tr("Power & heat")).clicked() {
                *goto = Some(crate::state::Tab::Power);
            }
            if small_btn(ui, tr("Why is it hot?")).clicked() {
                crate::ui::request(ui.ctx(), crate::ui::Req::Investigate("hot"));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(kind: Kind, awake: Option<bool>, driver: bool) -> Info {
        Info { id: "gpu.x".into(), name: "n".into(), vendor: "nvidia", kind, awake, driver: driver.then(|| "nvidia".into()) }
    }

    #[test]
    fn a_sleeping_card_is_normal_and_a_missing_driver_is_not() {
        let (w, ok) = state_words(&info(Kind::Dedicated, Some(false), true), false);
        assert!(ok && w.contains("Asleep to save the battery"));
        let (w, ok) = state_words(&info(Kind::Dedicated, Some(true), false), false);
        assert!(!ok && w.contains("No driver"));
        let (w, ok) = state_words(&info(Kind::Integrated, Some(true), true), false);
        assert!(ok && w.contains("built into the processor"));
        assert!(state_words(&info(Kind::Dedicated, Some(true), true), true).0.contains("firmware"));
    }
}
