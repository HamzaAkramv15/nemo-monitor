//! Settings of the monitor itself: the history (on or off, how long), the host for the network test, and the buttons that act on the history: export and forget.
//! Recording is off until the person turns it on, and the page says what it keeps.

use std::sync::atomic::Ordering;

use eframe::egui::{RichText, Ui};
use nemo_monitor_core::prefs::{self, Prefs};

use super::Env;
use crate::theme::*;
use crate::widgets::*;

pub struct PrefsState {
    pub prefs: Prefs,
    pub record_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    host_edit: String,
    confirm_forget: bool,
    msg: Option<String>,
}

impl PrefsState {
    pub fn new(p: Prefs, flag: std::sync::Arc<std::sync::atomic::AtomicBool>) -> PrefsState {
        flag.store(p.record, Ordering::Relaxed);
        PrefsState { host_edit: p.ping_host.clone(), prefs: p, record_flag: flag, confirm_forget: false, msg: None }
    }
    /// the one switch for keeping a history (shown on the History page)
    pub fn set_record(&mut self, on: bool) {
        self.prefs.record = on;
        self.save();
    }

    fn save(&mut self) {
        self.record_flag.store(self.prefs.record, Ordering::Relaxed);
        // the level is kept by the app, not by this page: never overwrite it with the copy read at start
        self.prefs.level = prefs::load().level;
        if let Err(e) = prefs::save(&self.prefs) {
            self.msg = Some(format!("Could not save the settings: {e}"));
        }
    }
}

pub fn show(ui: &mut Ui, env: &Env, s: &mut PrefsState, level: crate::level::Level) {
    use crate::level::Level;
    card(ui, |ui| {
        section(ui, crate::icons::Icon::History, &crate::i18n::tr("How long to keep the history"));
        dim(ui, crate::i18n::tr(if s.prefs.record { "Recording is on. Whether to record is decided on the History page." } else { "Recording is off. Whether to record is decided on the History page." }));
        ui.add_space(S2);
        ui.label(crate::i18n::tr("Keep it for"));
        let opts = [7i64, 30, 90, 365];
        let cur = opts.iter().position(|d| *d == s.prefs.keep_days).unwrap_or(2);
        if let Some(i) = chips(ui, &["7 days", "30 days", "90 days", "1 year"], cur, c_accent()) {
            s.prefs.keep_days = opts[i];
            s.save();
        }
        dim(ui, "Older readings are thinned (one a minute, then one every five minutes after two days, then one an hour after a month) before they are removed.");
        if let Some(n) = &env.store_note {
            ui.label(RichText::new(n).color(c_warn()));
        }
    });
    ui.add_space(S3);
    if level == Level::Beginner {
        if let Some(m) = &s.msg {
            card(ui, |ui| {
                ui.label(m);
            });
        }
        dim(ui, "More settings (the network test, exporting and erasing the history) are in Technical and Advanced.");
        return;
    }
    card(ui, |ui| {
        section(ui, crate::icons::Icon::Network, "Network test");
        dim(ui, "A host to ping now and then for packet loss and round-trip time. Empty means no test: nothing is sent.");
        ui.horizontal(|ui| {
            ui.add(eframe::egui::TextEdit::singleline(&mut s.host_edit).hint_text(crate::i18n::tr("for example 1.1.1.1")).desired_width(220.0));
            if small_btn(ui, "Apply").clicked() {
                let ok = nemo_monitor_core::prefs::parse(&format!("{{\"pingHost\":{}}}", serde_json::to_string(&s.host_edit).unwrap_or_default())).ping_host;
                if ok == s.host_edit.trim() {
                    s.prefs.ping_host = ok;
                    s.save();
                    s.msg = Some(if s.prefs.ping_host.is_empty() { "The network test is off.".into() } else { format!("Pinging {} from now on.", s.prefs.ping_host) });
                } else {
                    s.msg = Some("That is not a host name or address (letters, digits, dots, colons and dashes only).".into());
                }
            }
        });
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, crate::icons::Icon::Storage, "The history file");
        match &env.store {
            Some(st) => {
                let (readings, events) = st.lock().map(|g| g.count()).unwrap_or((0, 0));
                kv(ui, "readings kept", &readings.to_string());
                kv(ui, "events kept", &events.to_string());
                if level == Level::Advanced {
                    kv(ui, "last pass took", &format!("{} ms", env.last_tick_ms));
                    kv(ui, "settings file", &nemo_monitor_core::prefs::path().display().to_string());
                }
                kv(ui, "file", &if env.recording { nemo_monitor_core::store::default_path().display().to_string() } else { "none (memory only)".into() });
                ui.horizontal(|ui| {
                    if btn(ui, "Export readings as CSV").clicked() {
                        let now = nemo_monitor_core::metric::now_ms() as i64;
                        let out = nemo_px::paths::home().join(format!("nemo-monitor-{}.csv", now / 1000));
                        match st.lock().map(|g| g.export_csv("", 0, now)) {
                            Ok(Ok(csv)) => {
                                s.msg = Some(match std::fs::write(&out, csv) {
                                    Ok(()) => format!("Written to {}", out.display()),
                                    Err(e) => format!("Could not write the file: {e}"),
                                })
                            }
                            _ => s.msg = Some("Could not read the history.".into()),
                        }
                    }
                    if danger(ui, "Forget everything").clicked() {
                        s.confirm_forget = true;
                    }
                });
                if s.confirm_forget {
                    inset(ui, |ui| {
                        ui.label(RichText::new(crate::i18n::tr("Erase every reading, event and finding from the history?")).strong());
                        dim(ui, "This cannot be undone. The settings stay.");
                        ui.horizontal(|ui| {
                            if danger(ui, "Erase").clicked() {
                                nemo_monitor_core::changes::forget();
                                s.msg = Some(match st.lock().map(|mut g| g.forget()) {
                                    Ok(Ok(())) => "The history is empty.".into(),
                                    _ => "Could not erase the history.".into(),
                                });
                                s.confirm_forget = false;
                            }
                            if btn(ui, "Cancel").clicked() {
                                s.confirm_forget = false;
                            }
                        });
                    });
                }
            }
            None => dim(ui, "Starting…"),
        }
    });
    if let Some(m) = &s.msg {
        ui.add_space(S2);
        card(ui, |ui| {
            ui.label(m);
        });
    }
}
