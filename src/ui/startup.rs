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
    /// the failed service that is selected (its unit name), the log fetched for it, and a pending restart / clear
    fsel: Option<String>,
    journal: Option<(String, Option<String>)>,
    jrx: Option<(String, std::sync::mpsc::Receiver<Option<String>>)>,
    fconfirm: Option<(String, bool)>,
    /// why this one is selected ("Show me" from a finding)
    why: Option<String>,
}

/// the chip number of the failed services (the other chips are 0 to 3)
const FAILED: usize = 4;

fn hash_unit(u: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    u.hash(&mut h);
    h.finish()
}

fn reason_short(u: &nemo_monitor_core::linux::FailedUnit) -> String {
    match u.result.as_str() {
        "exit-code" => match u.exit_status {
            Some(c) => format!("Stopped with an error (code {c})"),
            None => "Stopped with an error".into(),
        },
        "signal" | "core-dump" => "Crashed".into(),
        "timeout" => "Timed out".into(),
        "start-limit-hit" => "Failed too often".into(),
        "" => "Failed".into(),
        o => format!("Failed ({o})"),
    }
}

/// the failed services: their own list (with the reason and the log), because "running or not" says nothing about them
fn failed_view(ui: &mut Ui, c: &Ctx, st: &mut StartState, level: Level) {
    let list = &c.slow.failed;
    let sel_unit = st.fsel.clone().filter(|u| list.iter().any(|f| &f.unit == u));
    let order: Vec<&nemo_monitor_core::linux::FailedUnit> = list.iter().collect();
    // the user's own first, then by name
    let mut idx: Vec<usize> = (0..order.len()).collect();
    idx.sort_by(|&a, &b| order[b].user.cmp(&order[a].user).then(order[a].title.to_lowercase().cmp(&order[b].title.to_lowercase())));
    let rows: Vec<Row> = idx.iter().map(|&i| {
        let u = order[i];
        Row { check: None, id: hash_unit(&u.unit), cells: vec![Cell::T(u.title.clone()), Cell::C(tr(if u.user { "Yours" } else { "The computer's" }).to_string(), c_dim()), Cell::C(tr(&reason_short(u)).to_string(), c_warn()), Cell::C(u.since.clone(), c_dim())] }
    }).collect();
    let cols = vec![
        Col { title: "Name", width: 0.0, right: false, help: "The service." },
        Col { title: "Whose", width: 124.0, right: false, help: "Yours (your own session) or the computer's." },
        Col { title: "What happened", width: 200.0, right: false, help: "Why systemd says it failed." },
        Col { title: "Since", width: 170.0, right: false, help: "When it stopped." },
    ];
    // a finished log request
    if let Some((u, rx)) = &st.jrx {
        if let Ok(t) = rx.try_recv() {
            let u = u.clone();
            st.journal = Some((u, t));
            st.jrx = None;
        }
    }
    let sel_id = sel_unit.as_ref().map(|u| hash_unit(u));
    let mut clicked: Option<u64> = None;
    split(
        ui,
        380.0,
        300.0,
        sel_unit.is_some(),
        |ui, _w, h| {
            let out = table::table(ui, &cols, &rows, sel_id, (usize::MAX, false), (h - 36.0).max(220.0));
            clicked = out.clicked;
        },
        |ui, _w| {
            card(ui, |ui| {
                let Some(u) = sel_unit.as_ref().and_then(|s| list.iter().find(|f| &f.unit == s)) else {
                    title(ui, &tr("Select a service"));
                    dim(ui, tr("Pick a row to see why it failed and what you can do."));
                    return;
                };
                ui.label(RichText::new(&u.title).size(18.0).strong());
                ui.horizontal_wrapped(|ui| {
                    pill(ui, &tr(if u.user { "Yours" } else { "The computer's" }), c_accent());
                    pill(ui, &tr("Failed"), c_bad());
                });
                if let Some(w) = &st.why {
                    ui.add_space(S1);
                    ui.add(egui::Label::new(RichText::new(crate::i18n::trf("Selected because of: {}", &[w])).color(c_info())).wrap());
                }
                ui.add_space(S1);
                ui.add(egui::Label::new(tr(&nemo_monitor_core::linux::explain_failure(u))).wrap());
                if level != Level::Beginner {
                    kv(ui, "Unit", &u.unit);
                }
                ui.add_space(S2);
                ui.separator();
                small_caps(ui, "What it said");
                match &st.journal {
                    Some((ju, Some(t))) if ju == &u.unit => {
                        ui.add(egui::Label::new(RichText::new(t).monospace().size(12.0)).wrap());
                    }
                    Some((ju, None)) if ju == &u.unit => dim(ui, tr("The log has nothing for it, or could not be read.")),
                    _ if st.jrx.as_ref().is_some_and(|(ju, _)| ju == &u.unit) => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0));
                            dim(ui, tr("Reading the log…"));
                        });
                    }
                    _ => {
                        if btn(ui, tr("Show what it said")).clicked() {
                            let (tx, rx) = std::sync::mpsc::channel();
                            let (unit, user) = (u.unit.clone(), u.user);
                            let ctx2 = ui.ctx().clone();
                            std::thread::spawn(move || {
                                let _ = tx.send(nemo_monitor_core::linux::unit_journal(&unit, user));
                                ctx2.request_repaint();
                            });
                            st.jrx = Some((u.unit.clone(), rx));
                        }
                    }
                }
                ui.add_space(S2);
                ui.separator();
                small_caps(ui, "What you can do");
                let cmd = format!("{}journalctl {}-u {} -n 50", "", if u.user { "--user " } else { "" }, u.unit);
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(mono(cmd.clone())).wrap());
                    if small_btn(ui, tr("Copy")).clicked() {
                        ui.ctx().copy_text(cmd.clone());
                    }
                });
                if u.user && nemo_monitor_core::startctl::valid_unit_name(&u.unit) {
                    ui.add_space(S1);
                    match st.fconfirm.clone() {
                        Some((cu, restart)) if cu == u.unit => {
                            inset(ui, |ui| {
                                ui.add(egui::Label::new(tr(if restart { "Try to start it again? Nothing else changes: if it fails again it simply shows up here again." } else { "Clear the failed mark? The service stays stopped and nothing is started; it only disappears from this list (and from the Check-up) until it fails again." })).wrap());
                                ui.horizontal(|ui| {
                                    if danger(ui, tr(if restart { "Start it again" } else { "Clear the mark" })).clicked() {
                                        let ok = std::process::Command::new("systemctl").args(["--user", if restart { "restart" } else { "reset-failed" }, &u.unit]).stdin(std::process::Stdio::null()).output().map(|o| o.status.success()).unwrap_or(false);
                                        st.msg = Some((tr(if ok { "Done. The list updates in a few seconds." } else { "systemd did not accept it." }).to_string(), ok));
                                        st.fconfirm = None;
                                    }
                                    if btn(ui, tr("Cancel")).clicked() {
                                        st.fconfirm = None;
                                    }
                                });
                            });
                        }
                        _ => {
                            ui.horizontal_wrapped(|ui| {
                                if btn(ui, tr("Start it again…")).clicked() {
                                    st.fconfirm = Some((u.unit.clone(), true));
                                    st.msg = None;
                                }
                                if btn(ui, tr("Clear the failed mark…")).clicked() {
                                    st.fconfirm = Some((u.unit.clone(), false));
                                    st.msg = None;
                                }
                            });
                        }
                    }
                } else if !u.user {
                    dim(ui, tr("It belongs to the computer, so this page only explains it. Nothing here changes it."));
                }
                dim(ui, tr("Nothing is switched off or restarted without your yes."));
                if let Some((m, ok)) = &st.msg {
                    ui.add(egui::Label::new(RichText::new(m).color(if *ok { c_good() } else { c_bad() })).wrap());
                }
            });
        },
    );
    if let Some(i) = clicked {
        if let Some(u) = list.iter().find(|u| hash_unit(&u.unit) == i) {
            st.fsel = Some(u.unit.clone());
            st.why = None;
            st.msg = None;
            st.fconfirm = None;
        }
    }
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
    // "Show me" from a finding about a service: the failed list, with that service selected
    if let Some(f) = super::take_focus(ui.ctx(), |t| matches!(t, nemo_monitor_core::state::Target::Service { .. })) {
        if let nemo_monitor_core::state::Target::Service { unit, .. } = f.target {
            st.kind = Some(FAILED);
            st.search.clear();
            if c.slow.failed.iter().any(|u| u.unit == unit) {
                st.fsel = Some(unit.clone());
                st.why = Some(f.reason);
                crate::table::scroll_to_row(hash_unit(&unit));
            } else {
                st.msg = Some((crate::i18n::trf("The service {} is no longer in the failed state.", &[&unit]), true));
            }
        }
    }
    let nfailed = c.slow.failed.len();
    let count = |k: StartKind| c.slow.startup.iter().filter(|i| start_kind(i) == k).count();
    let (apps, services, system) = (count(StartKind::App), count(StartKind::Service), count(StartKind::System));
    // beginners see their own apps and the services they added, and nothing of the system's own; the other levels start on everything
    let default_kind = if level == Level::Beginner { if apps > 0 || services == 0 { 0 } else { 1 } } else { 3 };
    let mut kind = st.kind.unwrap_or(default_kind);
    if level == Level::Beginner && (2..FAILED).contains(&kind) {
        kind = default_kind;
    }
    if kind == FAILED && nfailed == 0 {
        kind = default_kind;
    }
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.search).hint_text(tr("Search...")).desired_width(200.0));
        // (chip number, label): the failed ones come first when there are any, for every level
        let mut chip_list: Vec<(usize, String)> = vec![];
        if nfailed > 0 {
            chip_list.push((FAILED, format!("{} ({})", tr("Failed"), nfailed)));
        }
        chip_list.push((0, format!("{} ({})", tr("Apps"), apps)));
        chip_list.push((1, format!("{} ({})", tr("Services you added"), services)));
        if level != Level::Beginner {
            chip_list.push((2, format!("{} ({})", tr("System"), system)));
            chip_list.push((3, format!("{} ({})", tr("All"), apps + services + system)));
        }
        let refs: Vec<&str> = chip_list.iter().map(|x| x.1.as_str()).collect();
        let cur = chip_list.iter().position(|x| x.0 == kind).unwrap_or(0);
        if let Some(i) = chips(ui, &refs, cur, c_accent()) {
            st.kind = Some(chip_list[i].0);
            kind = chip_list[i].0;
        }
    });
    if kind == FAILED {
        failed_view(ui, c, st, level);
        return;
    }
    if level == Level::Beginner {
        dim(ui, crate::i18n::trf("{} of the computer's own services are not shown: they keep the computer itself running and are not yours to change. Switch to Technical to see them.", &[&system.to_string()]));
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
    // a column that says the same on every row says nothing: it is left out (and the title above names what is listed)
    let same_kind = items.iter().all(|i| owner(i) == owner(items[0]));
    let same_when = items.iter().all(|i| when(i, level) == when(items[0], level));
    let mut cols = vec![col("Name", 0.0, false, "The name of the app or service.")];
    if !same_kind {
        cols.push(col("Kind", 150.0, false, "An app you set to start, a service you added, or the system's own."));
    }
    cols.push(col("Running now", 100.0, false, "Whether it is running right now."));
    match level {
        Level::Beginner => {}
        Level::Intermediate => {
            if !same_when {
                cols.push(col("Starts", 140.0, false, "When the system starts it."))
            }
        }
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
            let mut cells = vec![Cell::T(it.label.clone())];
            if !same_kind {
                cells.push(Cell::C(tr(owner(it)).to_string(), c_dim()));
            }
            cells.push(match it.running_pid {
                Some(p) => Cell::C(if level == Level::Advanced { format!("pid {}", p) } else { "Yes".into() }, c_good()),
                None => Cell::C("No".into(), c_dim()),
            });
            match level {
                Level::Beginner => {}
                Level::Intermediate => {
                    if !same_when {
                        cells.push(Cell::T(when(it, level).to_string()))
                    }
                }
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
