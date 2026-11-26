//! Startup & Services: launch agents and daemons, explained.

use std::hash::{Hash, Hasher};

use eframe::egui::{self, RichText, Ui};

use super::Ctx;
use crate::data::StartupItem;
use crate::knowledge;
use crate::level::Level;
use crate::table::{self, Cell, Col, Row};
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct StartState {
    search: String,
    hide_apple: Option<bool>,
    sel: Option<u64>,
    sort: usize,
    desc: bool,
}

fn id(it: &StartupItem) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    it.path.hash(&mut h);
    h.finish()
}

fn when(it: &StartupItem, level: Level) -> &'static str {
    match (it.keep_alive, it.run_at_load) {
        (true, _) => level.pick("Always on", "Kept alive", "KeepAlive"),
        (false, true) => level.pick("Starts automatically", "At login/boot", "RunAtLoad"),
        _ => level.pick("Only when needed", "On demand", "On demand (triggers)"),
    }
}

/// the part of the computer an item belongs to: on Linux the scope tells (system services, your session, an app's autostart entry)
fn owner(it: &crate::data::StartupItem) -> &'static str {
    if cfg!(target_os = "linux") {
        return if it.scope.starts_with("Computer") {
            "System"
        } else if it.scope.contains("autostart") {
            "An app"
        } else {
            "Your session"
        };
    }
    knowledge::vendor(&it.label)
}

fn is_system(it: &crate::data::StartupItem) -> bool {
    if cfg!(target_os = "linux") {
        it.scope.starts_with("Computer") || it.scope.starts_with("Every user")
    } else {
        it.label.starts_with("com.apple.")
    }
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut StartState) {
    let level = c.level;
    about(
        ui,
        level,
        "Startup & services",
        "Some programs start by themselves when you turn on your computer or log in, and then keep running quietly. They can be useful (like cloud sync) or just slow things down. This list shows them, who made them, and whether they are running now.",
        "The system starts background jobs through 'launchd'. Launch agents run for your login; launch daemons run for the whole computer at boot. Items marked 'kept alive' are restarted if they quit. This view is read-only.",
        "Parsed from ~/Library/LaunchAgents, /Library/LaunchAgents and /Library/LaunchDaemons (plist keys Label, Program/ProgramArguments, RunAtLoad, KeepAlive, Disabled) joined with `launchctl list` for PID and last exit status. Login Items in System Settings (BTM) and Apple's own /System/Library jobs are not listed.",
    );
    ui.add_space(8.0);
    if !c.slow.ready {
        dim(ui, "Reading startup items...");
        return;
    }
    let hide_apple = st.hide_apple.unwrap_or(cfg!(target_os = "macos"));
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.search).hint_text("Search...").desired_width(240.0));
        if toggle(ui, if cfg!(target_os = "linux") { "Hide system items" } else { "Hide Apple items" }, hide_apple).clicked() {
            st.hide_apple = Some(!hide_apple);
        }
        dim(ui, format!("{} items installed", c.slow.startup.len()));
    });
    let q = st.search.to_lowercase();
    let mut items: Vec<&StartupItem> = c
        .slow
        .startup
        .iter()
        .filter(|i| !(hide_apple && is_system(i)))
        .filter(|i| q.is_empty() || i.label.to_lowercase().contains(&q) || i.program.to_lowercase().contains(&q))
        .collect();
    items.sort_by(|a, b| {
        let o = match st.sort {
            1 => owner(a).cmp(owner(b)),
            2 => a.running_pid.is_some().cmp(&b.running_pid.is_some()),
            3 => a.scope.cmp(&b.scope),
            _ => a.label.to_lowercase().cmp(&b.label.to_lowercase()),
        };
        if st.desc { o.reverse() } else { o }
    });
    ui.add_space(6.0);

    let col = |title: &'static str, width: f32, right: bool, help: &'static str| Col { title, width, right, help };
    let mut cols = vec![
        col("Name", 0.0, false, "The job's label."),
        col("Made by", 140.0, false, "Guessed from the label."),
        col("Running now", 100.0, false, "Whether launchd currently has a process for it."),
    ];
    match level {
        Level::Beginner => {}
        Level::Intermediate => cols.push(col("Starts", 140.0, false, "When the system starts it.")),
        Level::Advanced => {
            cols.push(col("Scope", 96.0, false, "Where the plist lives."));
            cols.push(col("Load", 46.0, false, "RunAtLoad: started automatically at login/boot."));
            cols.push(col("Keep", 46.0, false, "KeepAlive: restarted when it exits."));
            cols.push(col("CPU %", 58.0, true, "Live CPU of its process."));
            cols.push(col("RSS", 70.0, true, "Live resident memory of its process."));
            cols.push(col("Exit", 44.0, true, "Last exit status reported by launchctl."));
        }
    }
    let proc_of = |pid: Option<u32>| pid.and_then(|p| c.snap.procs.iter().find(|x| x.pid == p));
    let rows: Vec<Row> = items
        .iter()
        .map(|it| {
            let mut cells = vec![
                Cell::T(it.label.clone()),
                Cell::C(owner(it).to_string(), c_dim()),
                match it.running_pid {
                    Some(p) => Cell::C(if level == Level::Advanced { format!("pid {}", p) } else { "Yes".into() }, c_good()),
                    None => Cell::C("No".into(), c_dim()),
                },
            ];
            match level {
                Level::Beginner => {}
                Level::Intermediate => cells.push(Cell::T(when(it, level).to_string())),
                Level::Advanced => {
                    let pr = proc_of(it.running_pid);
                    cells.push(Cell::C(it.scope.split(' ').next().unwrap_or("").to_string(), c_dim()));
                    cells.push(Cell::T(if it.run_at_load { "yes".into() } else { "-".into() }));
                    cells.push(Cell::T(if it.keep_alive { "yes".into() } else { "-".into() }));
                    cells.push(Cell::T(pr.map(|p| format!("{:.1}", p.cpu)).unwrap_or("-".into())));
                    cells.push(Cell::T(pr.map(|p| crate::level::bytes(p.mem)).unwrap_or("-".into())));
                    cells.push(Cell::T(it.last_exit.map(|e| e.to_string()).unwrap_or("-".into())));
                }
            }
            Row { check: None, id: id(it), cells }
        })
        .collect();
    let avail = ui.available_size();
    if level == Level::Advanced {
        // Dense table on top, inspector below (same pattern as Processes).
        let dh = 270.0_f32.min(avail.y * 0.42);
        let th = (avail.y - dh - S3).max(200.0);
        let out = table::table(ui, &cols, &rows, st.sel, (st.sort, st.desc), th);
        if let Some(cix) = out.sort_col {
            if st.sort == cix { st.desc = !st.desc } else { st.sort = cix; st.desc = false }
        }
        if let Some(i) = out.clicked {
            st.sel = Some(i);
        }
        ui.add_space(S2);
        let sel = st.sel;
        egui::ScrollArea::vertical().id_salt("start_detail_adv").max_height(dh).auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| detail(ui, level, sel, &items));
        });
        return;
    }
    let dw = 400.0_f32.min(avail.x * 0.42);
    let tw = avail.x - dw - 12.0;
    let h = avail.y.max(320.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(tw, h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_width(tw);
            let out = table::table(ui, &cols, &rows, st.sel, (st.sort, st.desc), h - 36.0);
            if let Some(cix) = out.sort_col {
                if st.sort == cix { st.desc = !st.desc } else { st.sort = cix; st.desc = false }
            }
            if let Some(i) = out.clicked {
                st.sel = Some(i);
            }
        });
        ui.allocate_ui_with_layout(egui::vec2(dw, h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_width(dw);
            let sel = st.sel;
            egui::ScrollArea::vertical().id_salt("start_detail").auto_shrink([false, false]).show(ui, |ui| {
                card(ui, |ui| detail(ui, level, sel, &items));
            });
        });
    });
}

fn detail(ui: &mut Ui, level: Level, sel: Option<u64>, items: &[&StartupItem]) {
        let Some(it) = sel.and_then(|s| items.iter().find(|i| id(i) == s)) else {
            title(ui, "Select an item");
            dim(ui, "Pick a row to see what it does and how to turn it off.");
            return;
        };
        let vendor = owner(it);
        let is_sys = vendor == "Apple" || vendor == "System";
        ui.label(RichText::new(&it.label).size(18.0).strong());
        ui.horizontal_wrapped(|ui| {
            pill(ui, vendor, if is_sys { c_violet() } else { c_accent() });
            pill(ui, if it.running_pid.is_some() { "Running" } else { "Not running" }, if it.running_pid.is_some() { c_good() } else { c_dim() });
            if it.disabled {
                pill(ui, "Disabled", c_warn());
            }
        });
        ui.add_space(6.0);
        explain(
            ui,
            level,
            &format!("This is a small background program from {}. It {}.", vendor, if it.keep_alive { "is meant to stay running all the time" } else if it.run_at_load { "starts by itself when you log in or start the computer" } else { "only starts when something asks for it" }),
            &format!("A launchd job ({}). {}. Scope: {}.", vendor, match (it.keep_alive, it.run_at_load) { (true, _) => "It is restarted automatically if it exits", (_, true) => "It runs once at load", _ => "It is started on demand" }, it.scope),
            &format!("launchd plist at {}. RunAtLoad={}, KeepAlive={}, Disabled={}. Last exit status: {}.", it.path, it.run_at_load, it.keep_alive, it.disabled, it.last_exit.map(|e| e.to_string()).unwrap_or("n/a".into())),
        );
        ui.add_space(8.0);
        ui.separator();
        small_caps(ui, "Details");
        kv(ui, "Runs for", &it.scope);
        if !it.program.is_empty() {
            ui.label(RichText::new("Program").color(c_dim()));
            ui.add(egui::Label::new(RichText::new(&it.program).monospace().size(12.0)).wrap());
        }
        if level != Level::Beginner {
            ui.label(RichText::new("Defined in").color(c_dim()));
            ui.add(egui::Label::new(RichText::new(&it.path).monospace().size(12.0)).wrap());
        }
        if level == Level::Advanced {
            if let Some(e) = it.last_exit {
                kv(ui, "Last exit status", &e.to_string());
            }
        }
        ui.add_space(8.0);
        ui.separator();
        small_caps(ui, "Do I need it?");
        ui.add(egui::Label::new(level.pick(
            if is_sys { "Yes - it is part of the system. Leave it alone." } else { "Only if you still use the software that installed it. If you no longer use that app, you can remove the app and its helper goes with it." },
            if is_sys { "Apple's own item: leave it enabled." } else { "Third-party: safe to disable if you no longer use the owning app. Uninstall the app, or turn the item off in System Settings > General > Login Items & Extensions." },
            if is_sys { "System item; modifying it can break features and SIP-protected paths." } else { "Disable with `launchctl bootout gui/$UID <path>` or remove the plist; verify ownership first (`pkgutil --file-info`)." },
        )).wrap());
}
