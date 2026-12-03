//! Processes: the task-manager core.
//!
//! Beginner  - apps grouped, words instead of numbers, explanation panel.
//! Technical - process table (PID, CPU, memory, disk, user) + side panel.
//! Advanced  - dense full-width table (PPID, threads, nice, CPU time, RSS, virtual, I/O)
//!             with a tabbed inspector below: summary, live resources, lineage, command, sockets.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, RichText, Ui};

use super::Ctx;
use crate::data::ProcInfo;
use crate::knowledge::{self, Kind, Safety};
use crate::level::{self, Level};
use crate::table::{self, Cell, Col, Row};
use nemo_monitor_core::classify::{self, Class, Confidence};
use crate::theme::*;
use crate::widgets::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Name,
    Pid,
    Ppid,
    Threads,
    Nice,
    State,
    Cpu,
    CpuTime,
    Mem,
    Virt,
    Read,
    Write,
    Disk,
    User,
    Count,
    Kind,
    App,
    Started,
}

#[derive(Clone, PartialEq, Eq)]
enum Sel {
    Pid(u32),
    App(String),
}

pub struct ProcState {
    search: String,
    sort: SortKey,
    desc: bool,
    grouped: Option<bool>,
    /// which class of process is listed (None: all)
    kind: Option<KindFilter>,
    /// whose processes: everyone's, the ones the person started, or the ones the system started
    owner: Owner,
    /// the columns the person chose for the process table (None: the level's own set)
    cols: Option<Vec<String>>,
    /// why the selected process was picked ("Show me" from a finding), and the notice when the one asked for is gone
    why: Option<(String, u32, u64)>,
    notice: Option<String>,
    /// the package that owns the selected program, asked of the package manager once per program: (exe, answer)
    pkg: std::sync::Arc<std::sync::Mutex<Option<(String, Option<String>)>>>,
    sel: Option<Sel>,
    confirm: Option<u32>,
    msg: Option<(String, Instant, bool)>,
    tab: usize,
    // live history of the selected item (for the inspector charts)
    tracked: Option<Sel>,
    last_seq: u64,
    h_cpu: VecDeque<f32>,
    h_mem: VecDeque<f32>,
    h_rd: VecDeque<f32>,
    h_wr: VecDeque<f32>,
}

impl Default for ProcState {
    fn default() -> Self {
        ProcState {
            search: String::new(),
            sort: SortKey::Cpu,
            desc: true,
            grouped: None,
            kind: None,
            owner: Owner::All,
            cols: load_cols(),
            why: None,
            notice: None,
            pkg: Default::default(),
            sel: None,
            confirm: None,
            msg: None,
            tab: 0,
            tracked: None,
            last_seq: 0,
            h_cpu: VecDeque::new(),
            h_mem: VecDeque::new(),
            h_rd: VecDeque::new(),
            h_wr: VecDeque::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    All,
    Mine,
    System,
}

fn cols_file() -> std::path::PathBuf {
    nemo_monitor_core::prefs::path().with_file_name("processes.json")
}

fn load_cols() -> Option<Vec<String>> {
    let t = std::fs::read_to_string(cols_file()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&t).ok()?;
    let a: Vec<String> = v.get("columns")?.as_array()?.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).filter(|id| ALL_COLS.iter().any(|c| c.id == id)).collect();
    if a.is_empty() { None } else { Some(a) }
}

fn save_cols(c: &Option<Vec<String>>) {
    let f = cols_file();
    match c {
        Some(v) => {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, serde_json::json!({ "columns": v }).to_string());
        }
        None => {
            let _ = std::fs::remove_file(f);
        }
    }
}

impl ProcState {
    /// the individual table's columns: the person's choice, or the level's default
    fn columns(&self, level: Level) -> Vec<&'static str> {
        match &self.cols {
            Some(v) => ALL_COLS.iter().filter(|c| v.iter().any(|x| x == c.id)).map(|c| c.id).collect(),
            None => default_cols(level),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum KindFilter {
    Apps,
    /// the system's own components and the services that run in the background
    System,
    Helpers,
    CommandLine,
    Unknown,
}

impl KindFilter {
    fn of(k: Kind) -> KindFilter {
        match k {
            Kind::App => KindFilter::Apps,
            Kind::System | Kind::Background => KindFilter::System,
            Kind::Helper => KindFilter::Helpers,
            Kind::Terminal => KindFilter::CommandLine,
            Kind::Unknown => KindFilter::Unknown,
        }
    }
    fn label(self) -> &'static str {
        match self {
            KindFilter::Apps => "Apps",
            KindFilter::System => "System & services",
            KindFilter::Helpers => "App helpers",
            KindFilter::CommandLine => "Command line",
            KindFilter::Unknown => "Unknown",
        }
    }
}

/// what each class means, for the person (shown under the class in the inspector)
fn kind_meaning(k: Kind) -> &'static str {
    match k {
        Kind::App => "A program you (or the desktop) opened to do something: a browser, an editor, a game.",
        Kind::System => "A part of the operating system itself: the window manager, the sound server, the kernel's own threads.",
        Kind::Background => "A service that runs by itself in the background, usually started when the computer or your login starts.",
        Kind::Helper => "A piece of another program that does part of its work, such as one browser tab or the graphics.",
        Kind::Terminal => "Something started from a terminal or a remote login: a shell or a command you ran.",
        Kind::Unknown => "Nothing reliable says what this is. The details below show where it comes from.",
    }
}

struct Group {
    class: Class,
    app: String,
    count: usize,
    cpu: f32,
    mem: u64,
    read: u64,
    write: u64,
    pids: Vec<u32>,
    lead: ProcInfo,
}

fn kind_of_proc(p: &ProcInfo) -> Kind {
    classify::classify_cached(p).kind
}

/// what became of the process a finding was about
enum Found<'a> {
    /// the same process: same number AND same start time
    Yes(&'a ProcInfo),
    /// the number is now another program's (the process ended and the number was reused)
    Reused,
    /// no process has that number
    Ended,
}

fn find_target(procs: &[ProcInfo], pid: u32, start_time: u64) -> Found<'_> {
    match procs.iter().find(|p| p.pid == pid) {
        Some(p) if start_time == 0 || p.start_time == start_time => Found::Yes(p),
        Some(_) => Found::Reused,
        None => Found::Ended,
    }
}

fn hash_str(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn cpu_word(share: f32) -> (&'static str, Color32) {
    super::load_word(share)
}

fn mem_word(frac: f32) -> (&'static str, Color32) {
    if frac < 0.01 {
        ("tiny", c_good())
    } else if frac < 0.05 {
        ("small", c_good())
    } else if frac < 0.15 {
        ("medium", c_warn())
    } else {
        ("large", c_bad())
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= 300 {
        q.pop_front();
    }
    q.push_back(v);
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut ProcState) {
    let level = c.level;
    // another page asked for one application or one process ("Show me" on a finding, a name on the Overview)
    if let Some(app) = super::take_select(ui.ctx()) {
        st.kind = None;
        st.search.clear();
        st.owner = Owner::All;
        if st.grouped.unwrap_or(level == Level::Beginner) {
            st.sel = Some(Sel::App(app));
        } else if let Some(p) = c.snap.procs.iter().filter(|p| p.app == app).max_by_key(|p| p.mem) {
            st.sel = Some(Sel::Pid(p.pid));
        }
    }
    if let Some(f) = super::take_focus(ui.ctx(), |t| matches!(t, nemo_monitor_core::state::Target::Process { .. } | nemo_monitor_core::state::Target::App { .. })) {
        st.notice = None;
        st.why = None;
        match f.target {
            nemo_monitor_core::state::Target::Process { pid, start_time, name } => {
                // the process is identified by its number AND the time it started: a number alone may now belong to another program
                match find_target(&c.snap.procs, pid, start_time) {
                    Found::Yes(p) => {
                        // nothing may hide it: no search, no class or owner filter, and the process view (where every process has its own row)
                        st.search.clear();
                        st.kind = None;
                        st.owner = Owner::All;
                        st.grouped = Some(false);
                        st.sel = Some(Sel::Pid(pid));
                        st.tab = 0;
                        crate::table::scroll_to_row(pid as u64);
                        st.why = Some((f.reason, pid, p.start_time));
                    }
                    Found::Reused => st.notice = Some(crate::i18n::trf("The process \"{}\" (number {}) has ended, and its number now belongs to a different program, which is not selected.", &[&name, &pid.to_string()])),
                    Found::Ended => st.notice = Some(crate::i18n::trf("The process \"{}\" (number {}) has ended.", &[&name, &pid.to_string()])),
                }
            }
            nemo_monitor_core::state::Target::App { name } => {
                st.search.clear();
                st.kind = None;
                st.owner = Owner::All;
                if st.grouped.unwrap_or(level == Level::Beginner) {
                    st.sel = Some(Sel::App(name.clone()));
                } else if let Some(p) = c.snap.procs.iter().filter(|p| p.app == name).max_by_key(|p| p.mem) {
                    st.sel = Some(Sel::Pid(p.pid));
                    crate::table::scroll_to_row(p.pid as u64);
                }
                st.why = Some((f.reason, 0, 0));
            }
            _ => {}
        }
    }
    let ncores = c.snap.cores.len().max(1) as f32;
    let me = std::env::var("USER").unwrap_or_default();

    about(
        ui,
        level,
        "What am I looking at?",
        "Every program on your computer is a 'process'. Some are apps you opened; many more are helpers that keep the system running. Tap a row to find out what it is and whether you can safely close it.",
        "Each row is a running process with its CPU, memory and disk use. Click a column to sort, click a row for an explanation and the option to end it. Use 'Group by app' to fold helper processes into their app.",
        "Process table from /proc via sysinfo, enriched with ps (nice, priority, thread count). CPU % is per core (400% = four cores). RSS is resident memory; virtual is reserved address space. Select a row to inspect lineage, live resource history, command line and sockets.",
    );
    ui.add_space(S2);

    let grouped = st.grouped.unwrap_or(level == Level::Beginner);
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.search).hint_text(crate::i18n::tr("Search name, PID or user")).desired_width(240.0));
        if toggle(ui, "Group by app", grouped).clicked() {
            // switching between the application view and the process view keeps what was selected: an application becomes its main process, a process its application
            st.sel = match (&st.sel, grouped) {
                (Some(Sel::App(a)), true) => c.snap.procs.iter().filter(|p| &p.app == a).max_by_key(|p| (p.ppid.map(|pp| !c.snap.procs.iter().any(|q| q.pid == pp && &q.app == a)).unwrap_or(true), p.mem)).map(|p| Sel::Pid(p.pid)),
                (Some(Sel::Pid(pid)), false) => c.snap.procs.iter().find(|p| p.pid == *pid).map(|p| Sel::App(p.app.clone())),
                _ => None,
            };
            st.grouped = Some(!grouped);
        }
        // whose processes: one small drop-down instead of permanent buttons
        egui::ComboBox::from_id_salt("proc_owner")
            .selected_text(crate::i18n::tr(match st.owner { Owner::All => "Started by: anyone", Owner::Mine => "Started by: me", Owner::System => "Started by: the system" }))
            .show_ui(ui, |ui| {
                for (o, label) in [(Owner::All, "Anyone"), (Owner::Mine, "Me"), (Owner::System, "The system (other accounts)")] {
                    if ui.selectable_label(st.owner == o, crate::i18n::tr(label)).clicked() {
                        st.owner = o;
                        st.sel = None;
                    }
                }
            });
        // which columns the table shows (the application view has its own, fixed set)
        if !grouped {
            ui.menu_button(crate::i18n::tr("Columns"), |ui| {
                let cur = st.columns(level);
                let mut next: Vec<String> = cur.iter().map(|x| x.to_string()).collect();
                let mut changed = false;
                for c in ALL_COLS.iter().filter(|c| c.id != "name") {
                    let mut on = next.iter().any(|x| x == c.id);
                    if ui.checkbox(&mut on, crate::i18n::tr(c.title)).changed() {
                        changed = true;
                        if on {
                            next.push(c.id.to_string());
                        } else {
                            next.retain(|x| x != c.id);
                        }
                    }
                }
                ui.separator();
                if ui.button(crate::i18n::tr("Reset to the usual columns")).clicked() {
                    st.cols = None;
                    save_cols(&st.cols);
                    ui.close_menu();
                } else if changed {
                    next.push("name".into());
                    st.cols = Some(next);
                    save_cols(&st.cols);
                }
            });
        }
        dim(ui, crate::i18n::trf("{} processes", &[&c.snap.procs.len().to_string()]));
    });
    if let Some((m, t, ok)) = &st.msg {
        if t.elapsed() < Duration::from_secs(8) {
            ui.label(RichText::new(m).color(if *ok { c_good() } else { c_bad() }));
        }
    }
    // why this row is selected, or that the one asked for is gone
    if let Some(n) = st.notice.clone() {
        inset(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(n).color(c_warn())).wrap());
            if small_btn(ui, "Dismiss").clicked() {
                st.notice = None;
            }
        });
    }
    if let Some((why, pid, _)) = st.why.clone() {
        let alive = pid == 0 || c.snap.procs.iter().any(|p| p.pid == pid);
        inset(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(RichText::new(if alive { crate::i18n::trf("Selected because of: {}", &[&why]) } else { crate::i18n::trf("It was selected because of: {} — and it has ended since.", &[&why]) }).color(c_info())).wrap());
                if small_btn(ui, "Dismiss").clicked() {
                    st.why = None;
                }
            });
        });
    }
    ui.add_space(S1);

    // ---------------------------------------------------------- filter & group
    let q = st.search.to_lowercase();
    let mut procs: Vec<&ProcInfo> = c
        .snap
        .procs
        .iter()
        .filter(|p| match st.owner { Owner::All => true, Owner::Mine => p.user == me, Owner::System => p.user != me })
        .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.app.to_lowercase().contains(&q) || p.pid.to_string() == q || p.user.to_lowercase().contains(&q))
        .collect();
    // how many of each class there are (before the class filter, so the chips show what is there to choose from)
    let mut counts: std::collections::HashMap<KindFilter, usize> = Default::default();
    let mut groups: Vec<Group> = Vec::new();
    if grouped {
        let mut idx: HashMap<String, usize> = HashMap::new();
        for p in &procs {
            let i = *idx.entry(p.app.clone()).or_insert_with(|| {
                groups.push(Group { class: classify::classify_cached(p), app: p.app.clone(), count: 0, cpu: 0.0, mem: 0, read: 0, write: 0, pids: vec![], lead: (*p).clone() });
                groups.len() - 1
            });
            let g = &mut groups[i];
            g.count += 1;
            g.cpu += p.cpu;
            g.mem += p.mem;
            g.read += p.read_bps;
            g.write += p.write_bps;
            g.pids.push(p.pid);
            if p.mem > g.lead.mem && !p.exe.is_empty() {
                g.lead = (*p).clone();
            }
        }
        // the class of a group is the class of its own root process, not of whichever helper is biggest
        for g in groups.iter_mut() {
            let members: Vec<(&ProcInfo, Class)> = procs.iter().filter(|p| g.pids.contains(&p.pid)).map(|p| (*p, classify::classify_cached(p))).collect();
            if let Some(cl) = classify::group_class(&members) {
                g.class = cl;
            }
        }
        for g in &groups {
            *counts.entry(KindFilter::of(g.class.kind)).or_default() += 1;
        }
        if let Some(k) = st.kind {
            groups.retain(|g| KindFilter::of(g.class.kind) == k);
        }
    } else {
        for p in &procs {
            *counts.entry(KindFilter::of(kind_of_proc(p))).or_default() += 1;
        }
        if let Some(k) = st.kind {
            procs.retain(|p| KindFilter::of(kind_of_proc(p)) == k);
        }
    }

    // ------------------------------------------------------------ the class filter
    {
        let all: usize = counts.values().sum();
        let opts: Vec<Option<KindFilter>> = if level == Level::Beginner { vec![None, Some(KindFilter::Apps), Some(KindFilter::System)] } else { vec![None, Some(KindFilter::Apps), Some(KindFilter::System), Some(KindFilter::Helpers), Some(KindFilter::CommandLine), Some(KindFilter::Unknown)] };
        let labels: Vec<String> = opts.iter().map(|o| match o { None => format!("{} ({})", crate::i18n::tr("All"), all), Some(k) => format!("{} ({})", crate::i18n::tr(k.label()), counts.get(k).copied().unwrap_or(0)) }).collect();
        let refs: Vec<&str> = labels.iter().map(|x| x.as_str()).collect();
        let cur = opts.iter().position(|o| *o == st.kind).unwrap_or(0);
        if let Some(i) = chips(ui, &refs, cur, c_accent()) {
            st.kind = opts[i];
            st.sel = None;
        }
        ui.add_space(S1);
    }

    // ------------------------------------------------------------ columns+rows
    let (cols, keys, rows) = build_table(c, st, &procs, &groups, grouped, ncores);

    // ---------------------------------------------------------- selection+track
    if let Some(sel) = st.sel.clone() {
        if st.tracked.as_ref() != Some(&sel) {
            st.tracked = Some(sel.clone());
            st.h_cpu.clear();
            st.h_mem.clear();
            st.h_rd.clear();
            st.h_wr.clear();
            st.last_seq = 0;
        }
        if st.last_seq != c.seq {
            st.last_seq = c.seq;
            let (cpu, mem, rd, wr) = match &sel {
                Sel::Pid(p) => c.snap.procs.iter().find(|x| x.pid == *p).map(|x| (x.cpu, x.mem, x.read_bps, x.write_bps)).unwrap_or_default(),
                Sel::App(a) => groups.iter().find(|g| &g.app == a).map(|g| (g.cpu, g.mem, g.read, g.write)).unwrap_or_default(),
            };
            push(&mut st.h_cpu, cpu);
            push(&mut st.h_mem, mem as f32);
            push(&mut st.h_rd, rd as f32);
            push(&mut st.h_wr, wr as f32);
        }
    }
    let selected_id = match &st.sel {
        Some(Sel::Pid(p)) => Some(*p as u64),
        Some(Sel::App(a)) => Some(hash_str(a)),
        None => None,
    };

    let avail = ui.available_size();
    let on_sort = |st: &mut ProcState, col: usize| {
        if let Some(Some(k)) = keys.get(col) {
            if st.sort == *k {
                st.desc = !st.desc;
            } else {
                st.sort = *k;
                st.desc = !matches!(k, SortKey::Name | SortKey::User | SortKey::State);
            }
        }
    };
    let sort_col = keys.iter().position(|k| *k == Some(st.sort)).unwrap_or(0);

    if level == Level::Advanced {
        // ---- dense table on top, inspector below
        let insp_h = 330.0_f32.min(avail.y * 0.45);
        let table_h = (avail.y - insp_h - S3).max(200.0);
        let out = table::table(ui, &cols, &rows, selected_id, (sort_col, st.desc), table_h);
        if let Some(col) = out.sort_col {
            on_sort(st, col);
        }
        if let Some(id) = out.clicked {
            select(st, id, &groups, grouped);
        }
        ui.add_space(S2);
        inspector(ui, c, st, &groups, grouped, insp_h);
    } else {
        // side by side when there is room, stacked (list, then the selected process) when there is not
        let (desc, selected) = (st.desc, selected_id);
        let mut out_sort: Option<usize> = None;
        let mut out_click: Option<u64> = None;
        split(
            ui,
            420.0,
            300.0,
            st.sel.is_some(),
            |ui, _w, h| {
                let out = table::table(ui, &cols, &rows, selected, (sort_col, desc), (h - 34.0).max(240.0));
                out_sort = out.sort_col;
                out_click = out.clicked;
            },
            |ui, _w| side_detail(ui, c, st, &groups, grouped),
        );
        if let Some(col) = out_sort {
            on_sort(st, col);
        }
        if let Some(id) = out_click {
            select(st, id, &groups, grouped);
        }
    }
    confirm_dialog(ui.ctx(), c, st);
}

fn select(st: &mut ProcState, id: u64, groups: &[Group], grouped: bool) {
    st.why = None;
    st.sel = if grouped { groups.iter().find(|g| hash_str(&g.app) == id).map(|g| Sel::App(g.app.clone())) } else { Some(Sel::Pid(id as u32)) };
}

// ---------------------------------------------------------------- table build

fn build_table(c: &Ctx, st: &ProcState, procs: &[&ProcInfo], groups: &[Group], grouped: bool, ncores: f32) -> (Vec<Col>, Vec<Option<SortKey>>, Vec<Row>) {
    let level = c.level;
    let mem_total = c.snap.mem_total.max(1) as f32;
    let (key, desc) = (st.sort, st.desc);
    let col = |title: &'static str, width: f32, right: bool, help: &'static str| Col { title, width, right, help };

    if grouped {
        let mut ord: Vec<usize> = (0..groups.len()).collect();
        ord.sort_by(|&a, &b| {
            let (x, y) = (&groups[a], &groups[b]);
            let o = match key {
                SortKey::Name | SortKey::User => x.app.to_lowercase().cmp(&y.app.to_lowercase()),
                SortKey::Kind => kind_rank(x.class.kind).cmp(&kind_rank(y.class.kind)).then(x.app.to_lowercase().cmp(&y.app.to_lowercase())),
                SortKey::Mem | SortKey::Virt => x.mem.cmp(&y.mem),
                SortKey::Disk | SortKey::Read | SortKey::Write => (x.read + x.write).cmp(&(y.read + y.write)),
                SortKey::Count | SortKey::Pid | SortKey::Ppid | SortKey::Threads => x.count.cmp(&y.count),
                _ => x.cpu.total_cmp(&y.cpu),
            };
            if desc { o.reverse() } else { o }
        });
        let (cols, keys): (Vec<Col>, Vec<Option<SortKey>>) = match level {
            Level::Beginner => (
                vec![col("App", 0.0, false, "Apps and the helpers they started, added together."), col("Processor use", 170.0, false, "How much of the whole computer's processing power this app uses, and how it compares with the busiest app on the list."), col("Memory use", 210.0, false, "How much working memory it holds."), col("Kind", 130.0, false, "What kind of thing this is: an app, part of the system, a background service, an app helper, a command-line program, or unknown.")],
                vec![Some(SortKey::Name), Some(SortKey::Cpu), Some(SortKey::Mem), Some(SortKey::Kind)],
            ),
            _ => (
                vec![col("App", 0.0, false, "Processes grouped by app bundle."), col("Kind", 120.0, false, "App, part of the system, background service, app helper, command line or unknown. A ? means it is inferred, not confirmed."), col("Processes", 80.0, true, "Number of processes in this app."), col("CPU %", 170.0, false, "Sum of CPU use (100% = one core)."), col("Memory", 170.0, false, "Sum of resident memory."), col("Disk R / W", 160.0, true, "Bytes read / written per second.")],
                vec![Some(SortKey::Name), Some(SortKey::Kind), Some(SortKey::Count), Some(SortKey::Cpu), Some(SortKey::Mem), Some(SortKey::Disk)],
            ),
        };
        let rows = ord
            .iter()
            .map(|&i| {
                let g = &groups[i];
                let cells = match level {
                    Level::Beginner => {
                        let share = g.cpu / ncores;
                        let (w, cc) = cpu_word(share);
                        let mf = g.mem as f32 / mem_total;
                        let (mw, mc) = mem_word(mf);
                        // the bars are drawn against the busiest app on the list, so they show who uses more than whom even when the whole computer is calm
                        let top_share = ord.iter().map(|&k| groups[k].cpu / ncores).fold(2.0_f32, f32::max);
                        let top_mem = ord.iter().map(|&k| groups[k].mem as f32 / mem_total).fold(0.02_f32, f32::max);
                        vec![
                            Cell::T(format!("{}{}", g.app, if g.count > 1 { format!("  ({} parts)", g.count) } else { String::new() })),
                            Cell::Bar((share / top_share).min(1.0), cc, format!("{:.0} % · {}", share, crate::i18n::tr(w))),
                            Cell::Bar((mf / top_mem).min(1.0), mc, format!("{} · {}", level::bytes(g.mem), crate::i18n::tr(mw))),
                            Cell::C(kind_cell(&g.class), kind_color(g.class.kind)),
                        ]
                    }
                    _ => vec![
                        Cell::T(g.app.clone()),
                        Cell::C(kind_cell(&g.class), kind_color(g.class.kind)),
                        Cell::T(g.count.to_string()),
                        Cell::Bar((g.cpu / ncores / 50.0).min(1.0), load_color(g.cpu / ncores, 25.0, 60.0), format!("{:.1}", g.cpu)),
                        Cell::Bar((g.mem as f32 / mem_total * 4.0).min(1.0), c_accent(), level::bytes(g.mem)),
                        Cell::T(format!("{} / {}", level::bytes(g.read), level::bytes(g.write))),
                    ],
                };
                Row { check: None, id: hash_str(&g.app), cells }
            })
            .collect();
        return (cols, keys, rows);
    }

    let mut ord: Vec<usize> = (0..procs.len()).collect();
    ord.sort_by(|&a, &b| {
        let (x, y) = (procs[a], procs[b]);
        let o = match key {
            SortKey::Name => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
            SortKey::App => x.app.to_lowercase().cmp(&y.app.to_lowercase()).then(x.name.to_lowercase().cmp(&y.name.to_lowercase())),
            SortKey::Kind => kind_rank(kind_of_proc(x)).cmp(&kind_rank(kind_of_proc(y))).then(x.name.to_lowercase().cmp(&y.name.to_lowercase())),
            SortKey::Pid | SortKey::Count => x.pid.cmp(&y.pid),
            SortKey::Ppid => x.ppid.cmp(&y.ppid),
            SortKey::Threads => x.threads.cmp(&y.threads),
            SortKey::Nice => x.nice.cmp(&y.nice),
            SortKey::State => x.status.cmp(&y.status),
            SortKey::CpuTime => x.cpu_time_s.cmp(&y.cpu_time_s),
            SortKey::Started => x.start_time.cmp(&y.start_time),
            SortKey::Mem => x.mem.cmp(&y.mem),
            SortKey::Virt => x.virt.cmp(&y.virt),
            SortKey::Read => x.read_bps.cmp(&y.read_bps),
            SortKey::Write => x.write_bps.cmp(&y.write_bps),
            SortKey::Disk => (x.read_bps + x.write_bps).cmp(&(y.read_bps + y.write_bps)),
            SortKey::User => x.user.cmp(&y.user),
            SortKey::Cpu => x.cpu.total_cmp(&y.cpu),
        };
        // equal rows keep a fixed order (by number), so the table does not shuffle from one second to the next
        let o = o.then(x.pid.cmp(&y.pid));
        if desc { o.reverse() } else { o }
    });
    // the columns the person chose, in the table's own order (or the level's default set)
    let chosen = st.columns(level);
    let specs: Vec<&ColSpec> = ALL_COLS.iter().filter(|c| c.id == "name" || chosen.contains(&c.id)).collect();
    let cols: Vec<Col> = specs.iter().map(|c| col(c.title, c.width, c.right, c.help)).collect();
    let keys: Vec<Option<SortKey>> = specs.iter().map(|c| c.key).collect();
    let rows = ord
        .iter()
        .map(|&i| {
            let p = procs[i];
            let cl = classify::classify_cached(p);
            let cells = specs
                .iter()
                .map(|c| match c.id {
                    "name" => Cell::T(p.name.clone()),
                    "kind" => Cell::C(kind_cell(&cl), kind_color(cl.kind)),
                    "app" => Cell::C(p.app.clone(), c_dim()),
                    "pid" => Cell::T(p.pid.to_string()),
                    "ppid" => Cell::C(p.ppid.map(|x| x.to_string()).unwrap_or("-".into()), c_dim()),
                    "threads" => Cell::T(if p.threads > 0 { p.threads.to_string() } else { "-".into() }),
                    "nice" => Cell::T(p.nice.to_string()),
                    "state" => Cell::C(p.status.clone(), c_dim()),
                    "cpu" => Cell::Bar((p.cpu / ncores / 50.0).min(1.0), load_color(p.cpu / ncores, 25.0, 60.0), format!("{:.1}", p.cpu)),
                    "cputime" => Cell::T(level::duration(p.cpu_time_s)),
                    "mem" => Cell::Bar((p.mem as f32 / mem_total * 4.0).min(1.0), c_accent(), level::bytes(p.mem)),
                    "virt" => Cell::C(level::bytes(p.virt), c_dim()),
                    "disk" => Cell::T(format!("{} / {}", level::bytes(p.read_bps), level::bytes(p.write_bps))),
                    "read" => Cell::T(level::bytes(p.read_bps)),
                    "write" => Cell::T(level::bytes(p.write_bps)),
                    "started" => Cell::C(level::duration(p.run_secs), c_dim()),
                    "user" => Cell::C(p.user.clone(), c_dim()),
                    _ => Cell::T(String::new()),
                })
                .collect();
            Row { check: None, id: p.pid as u64, cells }
        })
        .collect();
    (cols, keys, rows)
}

/// one column the individual-process table can show
struct ColSpec {
    id: &'static str,
    title: &'static str,
    width: f32,
    right: bool,
    help: &'static str,
    key: Option<SortKey>,
}

const ALL_COLS: &[ColSpec] = &[
    ColSpec { id: "name", title: "Name", width: 0.0, right: false, help: "The program's name.", key: Some(SortKey::Name) },
    ColSpec { id: "kind", title: "Kind", width: 100.0, right: false, help: "App, System, Service, Helper, Command or Unknown. A ? marks a class that is inferred, not confirmed.", key: Some(SortKey::Kind) },
    ColSpec { id: "app", title: "Application", width: 150.0, right: false, help: "The application it belongs to, as its launcher names it.", key: Some(SortKey::App) },
    ColSpec { id: "pid", title: "PID", width: 84.0, right: true, help: "Process ID.", key: Some(SortKey::Pid) },
    ColSpec { id: "ppid", title: "PPID", width: 62.0, right: true, help: "Parent process ID: who started it.", key: Some(SortKey::Ppid) },
    ColSpec { id: "user", title: "User", width: 76.0, right: false, help: "Owner account; 'root' means the system.", key: Some(SortKey::User) },
    ColSpec { id: "cpu", title: "CPU %", width: 104.0, right: false, help: "Processor use. 100% = one full core.", key: Some(SortKey::Cpu) },
    ColSpec { id: "mem", title: "Memory", width: 112.0, right: false, help: "Resident memory: what it holds in RAM now.", key: Some(SortKey::Mem) },
    ColSpec { id: "disk", title: "Disk R / W", width: 118.0, right: true, help: "Reading from / writing to the drive, per second.", key: Some(SortKey::Disk) },
    ColSpec { id: "threads", title: "Threads", width: 62.0, right: true, help: "How many threads it runs.", key: Some(SortKey::Threads) },
    ColSpec { id: "nice", title: "Nice", width: 48.0, right: true, help: "Scheduling niceness (-20 high priority .. 19 low).", key: Some(SortKey::Nice) },
    ColSpec { id: "state", title: "State", width: 70.0, right: false, help: "Running, sleeping, stopped or zombie.", key: Some(SortKey::State) },
    ColSpec { id: "cputime", title: "CPU time", width: 82.0, right: true, help: "Total processor time since it started.", key: Some(SortKey::CpuTime) },
    ColSpec { id: "virt", title: "Virtual", width: 82.0, right: true, help: "Reserved address space (mostly not real memory).", key: Some(SortKey::Virt) },
    ColSpec { id: "read", title: "Read/s", width: 78.0, right: true, help: "Bytes read per second.", key: Some(SortKey::Read) },
    ColSpec { id: "write", title: "Write/s", width: 78.0, right: true, help: "Bytes written per second.", key: Some(SortKey::Write) },
    ColSpec { id: "started", title: "Running for", width: 90.0, right: true, help: "How long it has been running.", key: Some(SortKey::Started) },
];

/// the columns shown when the person has not chosen: a few at Beginner and Technical, the full set at Advanced
fn default_cols(level: Level) -> Vec<&'static str> {
    match level {
        Level::Advanced => vec!["name", "kind", "app", "pid", "ppid", "threads", "nice", "state", "cpu", "cputime", "mem", "virt", "read", "write", "user"],
        _ => vec!["name", "kind", "pid", "cpu", "mem", "disk", "user"],
    }
}

/// the order in a sorted-by-class table: applications first, the unknown last
fn kind_rank(k: Kind) -> u8 {
    match k {
        Kind::App => 0,
        Kind::Terminal => 1,
        Kind::Helper => 2,
        Kind::Background => 3,
        Kind::System => 4,
        Kind::Unknown => 5,
    }
}

// ---------------------------------------------------------------- selection data

struct Picked {
    class: Class,
    lead: ProcInfo,
    count: usize,
    cpu: f32,
    mem: u64,
    read: u64,
    write: u64,
    pids: Vec<u32>,
}

fn picked(c: &Ctx, st: &ProcState, groups: &[Group]) -> Option<Picked> {
    match st.sel.as_ref()? {
        Sel::App(a) => groups.iter().find(|g| &g.app == a).map(|g| Picked { class: g.class.clone(), lead: g.lead.clone(), count: g.count, cpu: g.cpu, mem: g.mem, read: g.read, write: g.write, pids: g.pids.clone() }),
        Sel::Pid(pid) => c.snap.procs.iter().find(|p| p.pid == *pid).map(|p| Picked { class: classify::classify_cached(p), lead: p.clone(), count: 1, cpu: p.cpu, mem: p.mem, read: p.read_bps, write: p.write_bps, pids: vec![p.pid] }),
    }
}

fn safety_advice(level: Level, s: Safety) -> &'static str {
    match s {
        Safety::Never => level.pick(
            "No. This is a core part of the system. Closing it could crash your computer or log you out.",
            "Not recommended. Ending a critical system process can crash or log out the session.",
            "Critical system component. SIGTERM may be ignored or trigger a watchdog/session restart; PID 0/1 cannot be killed.",
        ),
        Safety::Restarts => level.pick(
            "You can, but the system will simply start it again. It may flicker for a moment.",
            "Harmless but pointless: the system restarts it automatically, possibly after a brief glitch.",
            "A unit with Restart=: systemd starts it again. Useful to reset a wedged service.",
        ),
        Safety::Yes => level.pick(
            "Yes. Best way: switch to the app and quit it from its menu (or Ctrl+Q). If it is frozen, use the button below. Unsaved work may be lost.",
            "Yes. Quit normally from the app (Ctrl+Q) so it can save. Use End process only if it is unresponsive.",
            "User-level process. SIGTERM allows cleanup; reserve SIGKILL (Force Quit) for processes that ignore it.",
        ),
        Safety::Unknown => level.pick(
            "We are not sure what this is. Do not close it unless you know where it came from.",
            "Unknown. Check the path and owner first; ending it is usually safe if it is yours and unresponsive.",
            "Unclassified. Inspect the code signature (codesign -dv) and the parent before terminating.",
        ),
    }
}

/// the class as a table cell: the label, and a ? when it is only inferred, "?" alone when nothing is known
fn kind_cell(c: &Class) -> String {
    let l = crate::i18n::tr(c.kind.short());
    match c.confidence {
        Confidence::Confirmed => l.to_string(),
        Confidence::Inferred => format!("{l} ?"),
        Confidence::Unknown => l.to_string(),
    }
}

fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::System => c_violet(),
        Kind::App => c_accent(),
        Kind::Helper => c_info(),
        Kind::Background => c_warn(),
        Kind::Terminal => c_good(),
        Kind::Unknown => c_dim(),
    }
}

fn safety_color(s: Safety) -> Color32 {
    match s {
        Safety::Never => c_bad(),
        Safety::Restarts => c_warn(),
        Safety::Yes => c_good(),
        Safety::Unknown => c_dim(),
    }
}

// ---------------------------------------------------------------- side panel (Beginner/Technical)

fn side_detail(ui: &mut Ui, c: &Ctx, st: &mut ProcState, groups: &[Group], grouped: bool) {
    let level = c.level;
    egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("proc_detail").show(ui, |ui| {
        card(ui, |ui| {
            let Some(p) = picked(c, st, groups) else {
                if st.sel.is_some() {
                    dim(ui, "That process has ended.");
                } else {
                    title(ui, "Select a process");
                    dim(ui, level.pick(
                        "Tap any row on the left. You'll see what it is, what it is doing and whether it is safe to close.",
                        "Click a row for a description, its resource use and whether you can end it.",
                        "",
                    ));
                }
                return;
            };
            let info = knowledge::describe(&p.lead);
            let ncores = c.snap.cores.len().max(1) as f32;
            ui.label(RichText::new(if grouped { p.lead.app.clone() } else { crate::i18n::tr(&info.title).to_string() }).size(19.0).strong());
            ui.horizontal_wrapped(|ui| {
                pill(ui, info.safety.label(), safety_color(info.safety));
            });
            ui.add_space(S1);
            explain(ui, level, &info.beginner, &info.intermediate, &info.advanced);
            ui.add_space(S1);
            class_block(ui, c, st, &p, grouped);
            ui.add_space(S2);
            ui.separator();
            small_caps(ui, "Right now");
            if level == Level::Beginner {
                let (w, _) = cpu_word(p.cpu / ncores);
                let (mw, _) = mem_word(p.mem as f32 / c.snap.mem_total.max(1) as f32);
                ui.label(format!("Using the processor: {}.", w));
                ui.label(format!("Using memory: {} ({}).", mw, level::bytes_words(p.mem)));
                if p.read + p.write > 1_000_000 {
                    ui.label(crate::i18n::tr("It is busy reading or saving files."));
                }
                if grouped && p.count > 1 {
                    ui.label(format!("Made of {} separate parts that work together.", p.count));
                }
            } else {
                kv_grid(ui, "tech_kv", &[
                    ("CPU", format!("{:.1}%  ({:.1}% of machine)", p.cpu, p.cpu / ncores)),
                    ("Memory", level::bytes(p.mem)),
                    ("Disk", format!("{} read, {} written /s", level::bytes(p.read), level::bytes(p.write))),
                    (if grouped { "Processes" } else { "PID" }, if grouped { p.count.to_string() } else { p.lead.pid.to_string() }),
                    ("Owner", p.lead.user.clone()),
                    ("Running for", if grouped { "-".into() } else { level::duration(p.lead.run_secs) }),
                ]);
            }
            ui.add_space(S2);
            ui.separator();
            small_caps(ui, "Can I close it?");
            ui.add(egui::Label::new(safety_advice(level, info.safety)).wrap());
            ui.add_space(S2);
            end_button(ui, st, &p, &info, grouped);
        });
    });
}

fn end_button(ui: &mut Ui, st: &mut ProcState, p: &Picked, info: &knowledge::Info, grouped: bool) {
    let killable = info.safety != Safety::Never && p.lead.pid > 1 && p.lead.pid != std::process::id() && !p.lead.status.to_lowercase().contains("zombie");
    ui.horizontal(|ui| {
        if grouped {
            dim(ui, "To close a whole app, quit it from its menu (Ctrl+Q in most apps).");
        } else if { let r = ui.add_enabled(killable, egui::Button::new(RichText::new(crate::i18n::tr("End process...")).color(c_bad()))); crate::drive::reg("End process...", r.rect); r.clicked() } {
            st.confirm = Some(p.lead.pid);
        }
    });
    if !grouped {
        use nemo_monitor_core::procact::{self as pa, Action};
        let pid = p.lead.pid;
        let mine = pa::my_uid();
        let protected = info.safety == Safety::Never;
        let mut act: Option<(Action, &str)> = None;
        ui.horizontal_wrapped(|ui| {
            for (a, label, tip) in [(Action::Pause, "Pause", "Freeze it where it is; Resume continues it."), (Action::Resume, "Resume", "Continue a paused process."), (Action::Nice(10), "Lower priority", "Let other programs go first (niceness 10). It only slows this one when the computer is busy."), (Action::ForceEnd, "Force end", "Ends it at once without letting it save. Use only if End does not work.")] {
                let zombie = p.lead.status.to_lowercase().contains("zombie");
                let ok = pa::check_state(a, pid, std::process::id(), pa::owner_of(pid), mine, protected, zombie);
                let r = ui.add_enabled(ok.is_ok(), egui::Button::new(label)).on_hover_text(match &ok { Ok(()) => tip.to_string(), Err(e) => e.text().to_string() });
                if ok.is_ok() { crate::drive::reg(label, r.rect); } else { crate::drive::reg(&format!("{label} (unavailable)"), r.rect); }
                if r.clicked() {
                    act = Some((a, label));
                }
            }
        });
        if let Some((a, label)) = act {
            st.msg = Some(match pa::run(a, pid) {
                Ok(()) => (format!("{label}: done for {} (pid {pid}).", p.lead.name), Instant::now(), true),
                Err(e) => (format!("{label} failed: {e}"), Instant::now(), false),
            });
        }
    }
}

// ---------------------------------------------------------------- advanced inspector

fn inspector(ui: &mut Ui, c: &Ctx, st: &mut ProcState, groups: &[Group], grouped: bool, height: f32) {
    card(ui, |ui| {
        ui.set_min_height(height - 30.0);
        let Some(p) = picked(c, st, groups) else {
            section(ui, crate::icons::Icon::Processes, "Inspector");
            dim(ui, if st.sel.is_some() { "That process has ended." } else { "Select a row above to inspect its summary, live resource history, parent/child lineage, command line and sockets." });
            return;
        };
        let info = knowledge::describe(&p.lead);
        ui.horizontal(|ui| {
            ui.label(RichText::new(if grouped { p.lead.app.clone() } else { format!("{}  (pid {})", p.lead.name, p.lead.pid) }).size(17.0).strong());
            pill(ui, &kind_cell(&p.class), kind_color(p.class.kind));
            pill(ui, info.safety.label(), safety_color(info.safety));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                end_button(ui, st, &p, &info, grouped);
            });
        });
        if let Some(i) = chips(ui, &["Summary", "Resources", "Lineage", "Command", "Sockets"], st.tab, c_violet()) {
            st.tab = i;
        }
        ui.add_space(S1);
        egui::ScrollArea::vertical().id_salt("inspector_scroll").max_height(height - 96.0).auto_shrink([false, false]).show(ui, |ui| match st.tab {
            0 => inspector_summary(ui, c, &*st, &p, &info, grouped),
            1 => inspector_resources(ui, st),
            2 => inspector_lineage(ui, c, st, &p),
            3 => inspector_command(ui, &p),
            _ => inspector_sockets(ui, c, &p),
        });
    });
}

/// What this is and how we know: the class with how sure we are, where it came from, the evidence, the unit it runs in and (asked of the package manager, once, in the
/// background) the package that owns it. A group also gets its real memory (proportional set size), because the plain sum of resident memory counts every shared
/// library once per process.
fn class_block(ui: &mut Ui, c: &Ctx, st: &ProcState, p: &Picked, grouped: bool) {
    let cl = &p.class;
    ui.horizontal_wrapped(|ui| {
        pill(ui, &format!("{} · {}", crate::i18n::tr(cl.kind.label()), crate::i18n::tr(cl.confidence.label())), kind_color(cl.kind));
        pill(ui, &crate::i18n::tr(cl.origin.label()), c_dim());
    });
    ui.add(egui::Label::new(RichText::new(crate::i18n::tr(kind_meaning(cl.kind))).color(c_dim())).wrap());
    for e in &cl.evidence {
        ui.add(egui::Label::new(format!("•  {}", crate::i18n::tr(e))).wrap());
    }
    if cl.kind == Kind::Unknown || cl.confidence == Confidence::Inferred {
        ui.add(egui::Label::new(RichText::new(crate::i18n::tr(if cl.kind == Kind::Unknown { "Nothing reliable says what this is, so it is not guessed." } else { "This is concluded from its name or location, not confirmed by the system." })).color(c_dim())).wrap());
    }
    if let Some(u) = &cl.unit {
        kv(ui, &crate::i18n::tr("Runs as"), u);
    }
    if c.level != Level::Beginner {
        // the package: one question to the package manager per program, in a thread, remembered
        let exe = p.lead.exe.clone();
        if !exe.is_empty() {
            let cur = st.pkg.lock().ok().and_then(|g| g.clone());
            match cur {
                Some((e, ans)) if e == exe => match ans {
                    Some(a) => kv(ui, &crate::i18n::tr("Package"), &a),
                    None => kv(ui, &crate::i18n::tr("Package"), &crate::i18n::tr("not owned by a package")),
                },
                _ => {
                    kv(ui, &crate::i18n::tr("Package"), "…");
                    let slot = st.pkg.clone();
                    std::thread::spawn(move || {
                        let a = classify::package_of(&exe);
                        if let Ok(mut g) = slot.lock() {
                            *g = Some((exe, a));
                        }
                    });
                }
            }
        }
        if grouped && p.count > 1 {
            let (pss, n) = classify::pss_of(&p.pids);
            if n > 0 {
                kv_help(ui, &crate::i18n::tr("Real memory (PSS)"), &level::bytes(pss), &crate::i18n::tr("Shared libraries are divided among the processes that share them, so this is what the app really costs. The plain total counts a shared library once per process."));
            }
        }
    }
}

fn inspector_summary(ui: &mut Ui, c: &Ctx, st: &ProcState, p: &Picked, info: &knowledge::Info, grouped: bool) {
    let ncores = c.snap.cores.len().max(1) as f32;
    columns(ui, 2, |cols| {
        cols[0].add(egui::Label::new(RichText::new(&info.advanced).color(c_text())).wrap());
        cols[0].add_space(S2);
        cols[0].add(egui::Label::new(RichText::new(safety_advice(Level::Advanced, info.safety)).color(c_dim())).wrap());
        cols[0].add_space(S2);
        class_block(&mut cols[0], c, st, p, grouped);
        let l = &p.lead;
        kv_grid(&mut cols[1], "adv_sum", &[
            ("CPU", format!("{:.2}% of a core  ({:.2}% of machine)", p.cpu, p.cpu / ncores)),
            ("CPU time", level::duration(l.cpu_time_s)),
            ("RSS", format!("{} ({:.2}% of RAM)", level::bytes(p.mem), p.mem as f32 * 100.0 / c.snap.mem_total.max(1) as f32)),
            ("Virtual", level::bytes(l.virt)),
            ("Threads", if grouped { format!("{} processes", p.count) } else { l.threads.to_string() }),
            ("Nice / priority", format!("{} / {}", l.nice, l.pri)),
            ("State", l.status.clone()),
            ("Owner", l.user.clone()),
            ("Disk now", format!("R {}/s  W {}/s", level::bytes(p.read), level::bytes(p.write))),
            ("Disk lifetime", format!("R {}  W {}", level::bytes(l.total_read), level::bytes(l.total_written))),
            ("Running", level::duration(l.run_secs)),
        ]);
    });
}

fn inspector_resources(ui: &mut Ui, st: &ProcState) {
    use crate::state::History;
    columns(ui, 3, |cols| {
        cols[0].label(RichText::new(crate::i18n::tr("CPU (% of one core)")).strong());
        let mx = History::max_of(&st.h_cpu, 100.0) * 1.1;
        line_chart(&mut cols[0], &[Series { data: &st.h_cpu, color: c_accent(), name: "CPU %" }], mx, 120.0, 60, &|v| format!("{:.0}%", v));
        cols[1].label(RichText::new(crate::i18n::tr("Resident memory")).strong());
        let mx = History::max_of(&st.h_mem, 1e6) * 1.1;
        line_chart(&mut cols[1], &[Series { data: &st.h_mem, color: c_violet(), name: "RSS" }], mx, 120.0, 60, &|v| level::bytes(v as u64));
        cols[2].label(RichText::new(crate::i18n::tr("Disk I/O")).strong());
        let mx = History::max_of(&st.h_rd, 1e5).max(History::max_of(&st.h_wr, 1e5)) * 1.1;
        line_chart(&mut cols[2], &[Series { data: &st.h_rd, color: c_info(), name: "read" }, Series { data: &st.h_wr, color: c_good(), name: "write" }], mx, 120.0, 60, &|v| level::rate(v as u64));
    });
}

fn inspector_lineage(ui: &mut Ui, c: &Ctx, st: &mut ProcState, p: &Picked) {
    let by_pid: HashMap<u32, &ProcInfo> = c.snap.procs.iter().map(|x| (x.pid, x)).collect();
    let mut chain: Vec<&ProcInfo> = Vec::new();
    let mut cur = p.lead.ppid;
    while let Some(pp) = cur {
        if chain.len() > 12 {
            break;
        }
        match by_pid.get(&pp) {
            Some(x) => {
                chain.push(x);
                cur = x.ppid;
                if pp <= 1 {
                    break;
                }
            }
            None => break,
        }
    }
    chain.reverse();
    columns(ui, 2, |cols| {
        let ui0 = &mut cols[0];
        small_caps(ui0, "Ancestors (oldest first)");
        for (i, a) in chain.iter().enumerate() {
            ui0.horizontal(|ui| {
                ui.add_space(i as f32 * 14.0);
                ui.label(RichText::new(crate::i18n::tr(">")).color(c_faint()));
                ui.label(RichText::new(&a.name).strong());
                ui.label(mono(format!("pid {}", a.pid)).color(c_dim()));
            });
        }
        ui0.horizontal(|ui| {
            ui.add_space(chain.len() as f32 * 14.0);
            ui.label(RichText::new(crate::i18n::tr("*")).color(c_violet()));
            ui.label(RichText::new(&p.lead.name).strong().color(c_violet()));
            ui.label(mono(format!("pid {}", p.lead.pid)).color(c_dim()));
        });
        let ui1 = &mut cols[1];
        small_caps(ui1, "Children");
        let kids: Vec<&ProcInfo> = c.snap.procs.iter().filter(|x| p.pids.contains(&x.ppid.unwrap_or(0))).collect();
        if kids.is_empty() {
            dim(ui1, "No child processes.");
        }
        for k in kids.iter().take(18) {
            ui1.horizontal(|ui| {
                if small_btn(ui, "select").clicked() {
                    st.sel = Some(Sel::Pid(k.pid));
                }
                ui.label(RichText::new(&k.name).strong());
                ui.label(mono(format!("pid {}  {:.1}%  {}", k.pid, k.cpu, level::bytes(k.mem))).color(c_dim()));
            });
        }
        if kids.len() > 18 {
            dim(ui1, format!("... and {} more", kids.len() - 18));
        }
    });
}

fn inspector_command(ui: &mut Ui, p: &Picked) {
    let l = &p.lead;
    small_caps(ui, "Executable");
    inset(ui, |ui| {
        ui.add(egui::Label::new(mono(if l.exe.is_empty() { "(path not readable)".to_string() } else { l.exe.clone() })).wrap());
    });
    ui.add_space(S2);
    small_caps(ui, "Command line");
    inset(ui, |ui| {
        let cmd: String = l.cmd.chars().take(1200).collect();
        ui.add(egui::Label::new(mono(if cmd.is_empty() { "(not readable)".to_string() } else { cmd })).wrap());
    });
    ui.add_space(S2);
    ui.label(RichText::new(format!("Start time (epoch): {}   ·   owner: {}", l.start_time, l.user)).color(c_dim()));
}

fn inspector_sockets(ui: &mut Ui, c: &Ctx, p: &Picked) {
    let conns: Vec<_> = c.slow.conns.iter().filter(|x| p.pids.contains(&x.pid)).collect();
    if conns.is_empty() {
        dim(ui, "No open network sockets visible for this process (only your own processes can be inspected; others need administrator rights).");
        return;
    }
    egui::Grid::new("sock").num_columns(5).spacing([S4, 4.0]).show(ui, |ui| {
        for h in ["Proto", "Local", "Remote", "Service", "State"] {
            ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
        }
        ui.end_row();
        for x in conns.iter().take(40) {
            let port = x.remote.rsplit(':').next().unwrap_or("");
            ui.label(mono(&x.proto));
            ui.label(mono(&x.local));
            ui.label(mono(if x.remote.is_empty() { "*" } else { &x.remote }));
            ui.label(RichText::new(level::port_name(port).unwrap_or("")).color(c_dim()).size(12.0));
            ui.label(mono(&x.state));
            ui.end_row();
        }
    });
}

// ---------------------------------------------------------------- end process

fn confirm_dialog(ctx: &egui::Context, c: &Ctx, st: &mut ProcState) {
    let Some(pid) = st.confirm else { return };
    let name = c.snap.procs.iter().find(|p| p.pid == pid).map(|p| p.name.clone()).unwrap_or_default();
    let mut close = false;
    egui::Window::new("End this process?")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.add(egui::Label::new(format!("\"{}\" (PID {}) will be asked to quit. Anything unsaved in it may be lost.", name, pid)).wrap());
            ui.add_space(S1);
            dim(ui, "This sends a polite quit request (SIGTERM), the same as asking the program to shut down.");
            ui.add_space(S2);
            ui.horizontal(|ui| {
                if btn(ui, "Cancel").clicked() {
                    close = true;
                }
                if { let r = ui.add(egui::Button::new(RichText::new(crate::i18n::tr("End process")).strong()).fill(c_bad().linear_multiply(0.5))); crate::drive::reg("End process", r.rect); r.clicked() } {
                    st.msg = Some(match end_process(pid) {
                        Ok(m) => (m, Instant::now(), true),
                        Err(e) => (e, Instant::now(), false),
                    });
                    close = true;
                }
            });
        });
    if close {
        st.confirm = None;
    }
}

fn end_process(pid: u32) -> Result<String, String> {
    use sysinfo::{Pid, ProcessesToUpdate, Signal, System};
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
    let Some(proc_) = sys.process(p) else { return Err("That process has already ended.".into()) };
    let name = proc_.name().to_string_lossy().into_owned();
    match proc_.kill_with(Signal::Term) {
        Some(true) => Ok(format!("Asked {} to quit.", name)),
        Some(false) => Err(format!("The system refused: you may not own {}.", name)),
        None => {
            if proc_.kill() {
                Ok(format!("Stopped {}.", name))
            } else {
                Err(format!("Could not stop {}.", name))
            }
        }
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    fn p(pid: u32, start: u64, name: &str) -> ProcInfo {
        ProcInfo { pid, start_time: start, name: name.into(), ..Default::default() }
    }

    #[test]
    fn a_process_is_found_by_number_and_start_time_never_by_name() {
        let procs = vec![p(10, 1000, "worker"), p(11, 1000, "worker"), p(12, 2000, "other")];
        assert!(matches!(find_target(&procs, 11, 1000), Found::Yes(x) if x.pid == 11), "two processes with the same name: the right one");
        assert!(matches!(find_target(&procs, 12, 0), Found::Yes(_)), "a target with no start time recorded matches by number");
        assert!(matches!(find_target(&procs, 10, 999), Found::Reused), "the number now belongs to a program that started at another time");
        assert!(matches!(find_target(&procs, 99, 1000), Found::Ended), "no such number");
    }
}
