//! Startup & Services: launch agents and daemons, explained.

use std::hash::{Hash, Hasher};

use eframe::egui::{self, RichText, Ui};

use super::Ctx;
use crate::data::StartupItem;
use crate::knowledge;
use nemo_monitor_core::linux::{start_kind, StartKind};
use crate::i18n::tr;
use crate::level::Level;
use crate::table::{self, Cell, Col, Row};
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct StartState {
    search: String,
    /// which kind of item is listed: 0 apps, 1 services you added, 2 the system's own, 3 all (None: the level's default)
    kind: Option<usize>,
    sel: Option<u64>,
    sort: usize,
    desc: bool,
    /// a switch-off or switch-on waiting for the person's yes: the item's id and which way
    confirm: Option<(u64, bool)>,
    msg: Option<(String, bool)>,
}

fn id(it: &StartupItem) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    it.path.hash(&mut h);
    h.finish()
}

fn when(it: &StartupItem, level: Level) -> &'static str {
    match (it.keep_alive, it.run_at_load) {
        (true, _) => level.pick("Always on", "Restarted if it stops", "Restart=always"),
        (false, true) => level.pick("Starts automatically", "At login or boot", "Enabled at login/boot"),
        _ => level.pick("Only when needed", "On demand", "On demand (socket or timer)"),
    }
}

/// the part of the computer an item belongs to: on Linux the scope tells (system services, your session, an app's autostart entry)
fn owner(it: &crate::data::StartupItem) -> &'static str {
    if cfg!(target_os = "linux") {
        return match start_kind(it) {
            StartKind::App => "An app of yours",
            StartKind::Service => "A service you added",
            StartKind::System => "The system",
        };
    }
    knowledge::vendor(&it.label)
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut StartState) {
    let level = c.level;
    about(
        ui,
        level,
        "Startup & services",
        "Some programs start by themselves when you log in, and keep running quietly. They can be useful (like file sync) or just slow things down. 'Apps' are programs you have set to start with you. 'Services' are background helpers. The computer's own services are hidden here, because they are not yours to manage.",
        "Apps are autostart entries (~/.config/autostart). Services are systemd units: ones you added (in ~/.config/systemd or /etc/systemd) are listed as yours; the ones shipped with the system are under 'System'. Disable an app by turning its entry off; disable a unit with systemctl.",
        "Sources: ~/.config/autostart and /etc/xdg/autostart (desktop entries: Name, Exec, Hidden, X-GNOME-Autostart-enabled), `systemctl [--user] list-unit-files --state=enabled`, FragmentPath to tell your units from the system's, and MainPID/ActiveState for what runs now.",
    );
    ui.add_space(8.0);
    if !c.slow.ready {
        dim(ui, "Reading startup items...");
        return;
    }
    let count = |k: StartKind| c.slow.startup.iter().filter(|i| start_kind(i) == k).count();
    let (apps, services, system) = (count(StartKind::App), count(StartKind::Service), count(StartKind::System));
    // beginners see their own apps and the services they added, and nothing of the system's own; the other levels start on everything
    let default_kind = if level == Level::Beginner { if apps > 0 || services == 0 { 0 } else { 1 } } else { 3 };
    let mut kind = st.kind.unwrap_or(default_kind);
    if level == Level::Beginner && kind >= 2 {
        kind = default_kind;
    }
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.search).hint_text(tr("Search...")).desired_width(200.0));
        let mut labels: Vec<String> = vec![format!("{} ({})", tr("Apps"), apps), format!("{} ({})", tr("Services you added"), services)];
        if level != Level::Beginner {
            labels.push(format!("{} ({})", tr("System"), system));
            labels.push(format!("{} ({})", tr("All"), apps + services + system));
        }
        let refs: Vec<&str> = labels.iter().map(|x| x.as_str()).collect();
        if let Some(i) = chips(ui, &refs, kind, c_accent()) {
            st.kind = Some(i);
            kind = i;
        }
    });
    if level == Level::Beginner {
        dim(ui, crate::i18n::trf("{} of the computer's own services are not shown. Switch to Technical to see them.", &[&system.to_string()]));
    }
    let q = st.search.to_lowercase();
    let mut items: Vec<&StartupItem> = c
        .slow
        .startup
        .iter()
        .filter(|i| match kind { 0 => start_kind(i) == StartKind::App, 1 => start_kind(i) == StartKind::Service, 2 => start_kind(i) == StartKind::System, _ => true })
        .filter(|i| q.is_empty() || i.label.to_lowercase().contains(&q) || i.program.to_lowercase().contains(&q))
        .collect();
    if items.is_empty() {
        card(ui, |ui| {
            ui.add(egui::Label::new(tr(match kind { 0 => "No apps are set to start with your login. Nothing to turn off here.", 1 => "You have not added any background services of your own.", _ => "Nothing matches." })).wrap());
        });
        return;
    }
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
        col("Name", 0.0, false, "The name of the app or service."),
        col("Kind", 150.0, false, "An app you set to start, a service you added, or the system's own."),
        col("Running now", 100.0, false, "Whether it is running right now."),
    ];
    match level {
        Level::Beginner => {}
        Level::Intermediate => cols.push(col("Starts", 140.0, false, "When the system starts it.")),
        Level::Advanced => {
            cols.push(col("Scope", 96.0, false, "Whose it is: your login or the whole computer."));
            cols.push(col("Load", 46.0, false, "Starts by itself at login or boot."));
            cols.push(col("Keep", 46.0, false, "Restarted when it exits."));
            cols.push(col("CPU %", 58.0, true, "Live CPU of its process."));
            cols.push(col("RSS", 70.0, true, "Live resident memory of its process."));
            cols.push(col("Exit", 44.0, true, "Its last exit status (0 means it ended normally)."));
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
    if level == Level::Advanced && avail.x >= 760.0 {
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
        card(ui, |ui| detail(ui, level, &mut *st, &items));
        return;
    }
    let sel0 = st.sel;
    let (sort, desc) = (st.sort, st.desc);
    let mut clicked: Option<u64> = None;
    let mut sort_col: Option<usize> = None;
    split(
        ui,
        380.0,
        300.0,
        sel0.is_some(),
        |ui, _w, h| {
            let out = table::table(ui, &cols, &rows, sel0, (sort, desc), (h - 36.0).max(220.0));
            sort_col = out.sort_col;
            clicked = out.clicked;
        },
        |ui, _w| {
            card(ui, |ui| detail(ui, level, &mut *st, &items));
        },
    );
    if let Some(cix) = sort_col {
        if st.sort == cix { st.desc = !st.desc } else { st.sort = cix; st.desc = false }
    }
    if let Some(i) = clicked {
        st.sel = Some(i);
    }
}

fn detail(ui: &mut Ui, level: Level, st: &mut StartState, items: &[&StartupItem]) {
    let sel = st.sel;
    let Some(it) = sel.and_then(|s| items.iter().find(|i| id(i) == s)).copied() else {
        title(ui, &tr("Select an item"));
        dim(ui, tr("Pick a row to see what it does and how to turn it off."));
        return;
    };
    let kind = start_kind(it);
    let is_sys = kind == StartKind::System;
    ui.label(RichText::new(&it.label).size(18.0).strong());
    ui.horizontal_wrapped(|ui| {
        pill(ui, &tr(owner(it)), if is_sys { c_violet() } else { c_accent() });
        pill(ui, &tr(if it.running_pid.is_some() { "Running" } else { "Not running" }), if it.running_pid.is_some() { c_good() } else { c_dim() });
        if it.disabled {
            pill(ui, &tr("Switched off"), c_dim());
        }
    });
    ui.add_space(6.0);
    let what = match kind {
        StartKind::App => "A program you have set to start when you log in.",
        StartKind::Service => "A background helper you (or an administrator) added.",
        StartKind::System => "A background job that belongs to the computer itself.",
    };
    explain(
        ui,
        level,
        &format!("{} It {}.", what, if it.keep_alive { "is meant to stay running all the time" } else if it.run_at_load { "starts by itself when you log in or start the computer" } else { "only starts when something asks for it" }),
        &format!("{} {}. Scope: {}.", what, match (it.keep_alive, it.run_at_load) { (true, _) => "It is restarted automatically if it exits", (_, true) => "It is enabled at login or boot", _ => "It is started on demand" }, it.scope),
        &format!("{} Defined in {}. Enabled at start: {}, restart on exit: {}, switched off: {}. Last exit status: {}.", what, it.path, it.run_at_load, it.keep_alive, it.disabled, it.last_exit.map(|e| e.to_string()).unwrap_or("n/a".into())),
    );
    ui.add_space(8.0);
    ui.separator();
    small_caps(ui, "Details");
    kv(ui, "Runs for", &it.scope);
    if !it.program.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Program")).color(c_dim()));
        ui.add(egui::Label::new(RichText::new(&it.program).monospace().size(12.0)).wrap());
    }
    if level != Level::Beginner {
        ui.label(RichText::new(crate::i18n::tr("Defined in")).color(c_dim()));
        ui.add(egui::Label::new(RichText::new(&it.path).monospace().size(12.0)).wrap());
    }
    if level == Level::Advanced {
        if let Some(e) = it.last_exit {
            kv(ui, "Last exit status", &e.to_string());
        }
    }
    ui.add_space(8.0);
    ui.separator();
    small_caps(ui, "Why does it start?");
    let why = if it.scope.contains("autostart") {
        if it.user_added { "There is an entry for it in your own autostart folder, so your desktop starts it every time you log in." } else { "The system ships an autostart entry for it, so every user's desktop starts it at login." }
    } else if it.scope.starts_with("Your") {
        if it.user_added { "It is a service of your own user manager that you (or a program you installed) switched on, so it starts with your login." } else { "It is a service that comes with the system and starts with your login." }
    } else {
        "It is a service of the computer that is switched on, so it starts when the computer does."
    };
    ui.add(egui::Label::new(tr(why)).wrap());
    ui.add_space(8.0);
    ui.separator();
    small_caps(ui, "Do I need it?");
    let off_cmd = if it.scope.contains("autostart") { format!("remove or edit {}", it.path) } else if it.scope.starts_with("Your") { format!("systemctl --user disable --now {}", it.label) } else { format!("sudo systemctl disable --now {}", it.label) };
    ui.add(egui::Label::new(tr(level.pick(
        if is_sys { "Yes: it is part of the system. Leave it alone." } else { "Only if you still use the program it belongs to. If you no longer use it, you can stop it from starting (see below)." },
        if is_sys { "It ships with the system: leave it enabled unless you know why you would not." } else { "Safe to switch off if you no longer use the program it belongs to." },
        if is_sys { "System unit: changing it can break features that depend on it (check `systemctl list-dependencies --reverse`)." } else { "Check what depends on it first (`systemctl list-dependencies --reverse`), then switch it off." },
    ))).wrap());
    if !is_sys && level != Level::Beginner {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(mono(off_cmd.clone())).wrap());
            if small_btn(ui, tr("Copy")).clicked() {
                ui.ctx().copy_text(off_cmd.clone());
            }
        });
    }
    // switching it off or on, for what is the person's own; the system's own is explained, not offered
    ui.add_space(S2);
    let plan = nemo_monitor_core::startctl::plan(it);
    let me = id(it);
    let off = it.disabled == false;
    match (&plan, st.confirm) {
        (nemo_monitor_core::startctl::Plan::No(why), _) => {
            ui.add_enabled(false, egui::Button::new(tr("Turn off")));
            dim(ui, tr(why));
        }
        (_, Some((cid, to_off))) if cid == me => {
            inset(ui, |ui| {
                ui.label(RichText::new(tr(if to_off { "Turn this off?" } else { "Turn this on?" })).strong());
                ui.add(egui::Label::new(nemo_monitor_core::startctl::describe(&plan, to_off)).wrap());
                dim(ui, tr("You can reverse it here at any time."));
                ui.horizontal(|ui| {
                    if danger(ui, tr(if to_off { "Turn off" } else { "Turn on" })).clicked() {
                        st.msg = Some(match nemo_monitor_core::startctl::apply(&plan, to_off) {
                            Ok(m) => (m, true),
                            Err(e) => (e, false),
                        });
                        st.confirm = None;
                    }
                    if btn(ui, tr("Cancel")).clicked() {
                        st.confirm = None;
                    }
                });
            });
        }
        _ => {
            ui.horizontal_wrapped(|ui| {
                if btn(ui, tr(if off { "Turn off…" } else { "Turn on…" })).clicked() {
                    st.confirm = Some((me, off));
                    st.msg = None;
                }
            });
        }
    }
    if let Some((m, ok)) = &st.msg {
        ui.add(egui::Label::new(RichText::new(m).color(if *ok { c_good() } else { c_bad() })).wrap());
        if *ok {
            dim(ui, tr("The list updates in a few seconds."));
        }
    }
}
