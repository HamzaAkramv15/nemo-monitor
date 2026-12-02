//! Hardware: what this computer is made of: the machine, the processor, the system, the graphics, USB devices, sound cards and screens, each fact with where it was
//! read. Serial numbers are never read. A field the machine leaves empty or the person may not read says so in its own words.

use eframe::egui::{self, RichText, Ui};
use nemo_monitor_core::metric::State;

use super::Env;
use crate::theme::*;
use crate::widgets::*;

pub fn show(ui: &mut Ui, env: &Env, level: crate::level::Level) {
    use crate::level::Level;
    if env.facts.is_empty() {
        dim(ui, "Reading the hardware…");
        return;
    }
    dim(ui, "Serial numbers are not read, so this page is safe to show to someone else.");
    ui.add_space(S2);
    let mut sections: Vec<&'static str> = vec![];
    for f in &env.facts {
        if !sections.contains(&f.section) {
            sections.push(f.section);
        }
    }
    for sec in sections {
        card(ui, |ui| {
            section(ui, crate::icons::Icon::Hardware, sec);
            for f in env.facts.iter().filter(|f| f.section == sec && (level != Level::Beginner || f.value.is_some() || matches!(f.state, State::Denied { .. }))) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(&f.key)).color(c_dim()));
                    match (&f.value, &f.state) {
                        (Some(v), _) => {
                            ui.add(egui::Label::new(RichText::new(v).strong()).wrap());
                        }
                        (None, State::Denied { why, .. }) => {
                            ui.add(egui::Label::new(RichText::new(format!("{} {}", crate::i18n::tr("needs administrator rights:"), crate::i18n::tr(why))).color(c_dim())).wrap());
                        }
                        (None, State::Unavailable(why)) => {
                            ui.add(egui::Label::new(RichText::new(format!("— ({})", crate::i18n::tr(why))).color(c_dim())).wrap());
                        }
                        _ => {
                            ui.label(crate::i18n::tr("—"));
                        }
                    };
                });
                // what only an administrator can read: the command that shows it, to copy and run in a terminal
                if let (None, State::Denied { fix, .. }) = (&f.value, &f.state) {
                    if !fix.is_empty() && level != Level::Beginner {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::Label::new(mono(fix.clone())).wrap());
                            if small_btn(ui, "Copy").clicked() {
                                ui.ctx().copy_text(fix.clone());
                            }
                        });
                    }
                }
                if level == Level::Advanced {
                    ui.add(egui::Label::new(RichText::new(format!("[{}]", f.source)).monospace().size(11.0).color(c_faint())).wrap());
                }
            }
        });
        ui.add_space(S2);
    }
}
