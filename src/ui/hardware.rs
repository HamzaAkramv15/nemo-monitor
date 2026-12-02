//! Hardware: what this computer is made of: the machine, the processor, the system, the graphics, USB devices, sound cards and screens, each fact with where it was
//! read. Serial numbers are never read. A field the machine leaves empty or the person may not read says so in its own words.

use eframe::egui::{RichText, Ui};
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
            for f in env.facts.iter().filter(|f| f.section == sec && (level != Level::Beginner || f.value.is_some())) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&f.key).color(c_dim()));
                    if level == Level::Advanced {
                        ui.label(mono(format!("[{}]", f.source)));
                    }
                    match (&f.value, &f.state) {
                        (Some(v), _) => ui.label(RichText::new(v).strong()),
                        (None, State::Denied { why, .. }) => ui.label(RichText::new(format!("needs permission: {why}")).color(c_dim())),
                        (None, State::Unavailable(why)) => ui.label(RichText::new(format!("— ({why})")).color(c_dim())),
                        _ => ui.label(crate::i18n::tr("—")),
                    };
                });
            }
        });
        ui.add_space(S2);
    }
}
