pub mod cleanup;
pub mod diagnostics;
pub mod details;
pub mod graphics;
pub mod health;
pub mod hardware;
pub mod investigate;
pub mod prefs;
pub mod timeline;
pub mod history;
pub mod network;
pub mod overview;
pub mod performance;
pub mod processes;
pub mod startup;
pub mod storage;

use crate::data::{Slow, Snapshot};
use crate::diagnostics::Check;
use crate::level::Level;
use crate::state::{History, Tab};

/// Read-only view of everything a tab needs to draw itself.
pub struct Ctx<'a> {
    pub snap: &'a Snapshot,
    pub slow: &'a Slow,
    pub hist: &'a History,
    pub level: Level,
    pub findings: &'a [Check],
    /// Increments once per new sample (used to record per-item histories).
    pub seq: u64,
    pub samples: &'a [crate::history::Sample],
    pub usage: &'a crate::history::UsageStore,
    /// what the desktop said about its own health (None until the first answer)
    pub health: Option<&'a crate::nemo::Fetched>,
    /// the hub's readings (temperatures, power, pressure) and the history store
    pub env: &'a Env,
    /// what changed since about a day ago
    pub changes: &'a ChangesView,
}

/// the answer to "what changed since yesterday?", worked out once when the lists change
#[derive(Clone, Default)]
pub struct ChangesView {
    pub items: Vec<nemo_monitor_core::changes::Change>,
    /// something from about a day ago was there to compare with
    pub compared: bool,
    /// the note about start-up entries and failed services is being kept (the history switch is on)
    pub noting: bool,
}

/// What the new pages read of the hub, copied once per frame (a few dozen readings): the window never holds the hub's lock while it draws.
#[derive(Clone, Default)]
pub struct Env {
    pub latest: Vec<nemo_monitor_core::metric::Metric>,
    pub facts: Vec<nemo_monitor_core::collect::hw::Fact>,
    pub store: Option<std::sync::Arc<std::sync::Mutex<nemo_monitor_core::store::Store>>>,
    pub top_cpu: Vec<(String, f32)>,
    pub top_mem: Vec<(String, u64)>,
    pub recording: bool,
    pub last_tick_ms: u64,
    pub store_note: Option<String>,
    pub threads: usize,
}

impl Env {
    pub fn of(h: &nemo_monitor_core::hub::Hub) -> Env {
        Env {
            latest: h.latest.clone(),
            facts: h.facts.clone(),
            store: h.store.clone(),
            top_cpu: h.top_cpu.clone(),
            top_mem: h.top_mem.clone(),
            recording: h.recording,
            last_tick_ms: h.last_tick_ms,
            store_note: h.store_note.clone(),
            threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        }
    }
}

/// A tab asks to be switched by setting this.
pub type Goto = Option<Tab>;

/// One-shot requests from any screen to the app shell (analysis windows, reports).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Req {
    Why,
    /// open the answer to one of the investigations ("slow", "hot", "battery", "memory", "disk", "boot", "network", "crash")
    Investigate(&'static str),
    ReportOpen,
    ReportCopy,
}

const REQ_ID: &str = "tasklens_request";

pub fn request(ctx: &eframe::egui::Context, r: Req) {
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(REQ_ID), r));
}

pub fn take_request(ctx: &eframe::egui::Context) -> Option<Req> {
    let id = eframe::egui::Id::new(REQ_ID);
    let r = ctx.data(|d| d.get_temp::<Req>(id));
    if r.is_some() {
        ctx.data_mut(|d| d.remove::<Req>(id));
    }
    r
}

/// the sentence under the verdict, in the current language: what is the matter (the findings that cause it) or that nothing needs doing
pub fn verdict_sub(v: &crate::diagnostics::Verdict) -> String {
    use crate::diagnostics::Sev;
    use crate::i18n::{tr, trf};
    match v.sev {
        Sev::Good if v.notes == 0 => tr("Everything we looked at is in a normal range.").to_string(),
        Sev::Good | Sev::Note => trf("{} small thing(s) are worth knowing about. Nothing needs doing.", &[&v.notes.to_string()]),
        _ => {
            let why: Vec<String> = v.reasons.iter().map(|r| tr(&r.1).to_lowercase()).collect();
            trf("Because: {}.", &[&why.join("; ")])
        }
    }
}

/// the shared memory verdict for the live numbers: what every page shows about "is memory a problem" comes from here
pub fn memory_verdict(c: &Ctx) -> nemo_monitor_core::memstate::MemVerdict {
    use nemo_monitor_core::diagnostics::MemPressure;
    let s = c.snap;
    nemo_monitor_core::memstate::assess(&nemo_monitor_core::memstate::MemInput {
        total: s.mem_total,
        available: s.mem_avail,
        swap_total: s.swap_total,
        swap_used: s.swap_used,
        pressure: MemPressure { swap_out_bps: s.swap_out_bps.map(|_| History::avg(&c.hist.swap_out, 30)), psi_some: s.psi_mem.map(|p| p.0), psi_full: s.psi_mem.map(|p| p.1) },
    })
}

/// the colour a memory figure gets: from the verdict, never from how full the memory looks
pub fn memory_color(c: &Ctx) -> eframe::egui::Color32 {
    use nemo_monitor_core::diagnostics::Sev;
    match memory_verdict(c).sev {
        Sev::Good => crate::theme::c_good(),
        Sev::Note => crate::theme::c_info(),
        Sev::Warn => crate::theme::c_warn(),
        Sev::Bad => crate::theme::c_bad(),
    }
}

/// A "Show me" that goes to the thing itself: the target, and the sentence that says why it was picked (kept visible on the page that receives it)
#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub target: nemo_monitor_core::state::Target,
    pub reason: String,
}

/// ONE vocabulary for how much of the computer something uses, everywhere (Overview, Processes, Performance): resting, light, moderate, heavy. `pct` is the share of the
/// whole computer's processing power, 0 to 100.
pub fn load_word(pct: f32) -> (&'static str, eframe::egui::Color32) {
    if pct < 3.0 {
        ("resting", crate::theme::c_good())
    } else if pct < 20.0 {
        ("light", crate::theme::c_good())
    } else if pct < 50.0 {
        ("moderate", crate::theme::c_warn())
    } else {
        ("heavy", crate::theme::c_bad())
    }
}

/// the same four words, capitalised, for a tile's headline
pub fn load_word_cap(pct: f32) -> &'static str {
    match load_word(pct).0 {
        "resting" => "Resting",
        "light" => "Light",
        "moderate" => "Moderate",
        _ => "Heavy",
    }
}

const FOCUS_ID: &str = "nemo_monitor_focus";

pub fn focus(ctx: &eframe::egui::Context, target: nemo_monitor_core::state::Target, reason: impl Into<String>) {
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(FOCUS_ID), Some(Focus { target, reason: reason.into() })));
}

/// the pending request, without taking it (the app opens the right page; the page then takes it)
pub fn peek_focus(ctx: &eframe::egui::Context) -> Option<Focus> {
    ctx.data(|d| d.get_temp::<Option<Focus>>(eframe::egui::Id::new(FOCUS_ID)).flatten())
}

/// take the pending request when `want` says it is for this page
pub fn take_focus(ctx: &eframe::egui::Context, want: impl Fn(&nemo_monitor_core::state::Target) -> bool) -> Option<Focus> {
    ctx.data_mut(|d| {
        let id = eframe::egui::Id::new(FOCUS_ID);
        let f: Option<Focus> = d.get_temp::<Option<Focus>>(id).flatten();
        match f {
            Some(f) if want(&f.target) => {
                d.insert_temp::<Option<Focus>>(id, None);
                Some(f)
            }
            _ => None,
        }
    })
}

/// the "Show me" button of a finding: with a target it goes to that exact object, without one to the page
pub fn show_me(ui: &mut eframe::egui::Ui, label: String, small: bool, tab: crate::state::Tab, target: Option<&nemo_monitor_core::state::Target>, why: &str, goto: &mut Goto) {
    let r = if small { crate::widgets::small_btn(ui, label) } else { crate::widgets::btn(ui, label) };
    if r.clicked() {
        match target {
            Some(t) => focus(ui.ctx(), t.clone(), why.to_string()),
            None => *goto = Some(tab),
        }
    }
}

const SELECT_ID: &str = "nemo_monitor_select_app";

/// ask the Processes page to select an application (by the name it groups under); `take_select` hands it over once
pub fn select_app(ctx: &eframe::egui::Context, app: &str) {
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(SELECT_ID), app.to_string()));
}

pub fn take_select(ctx: &eframe::egui::Context) -> Option<String> {
    ctx.data_mut(|d| {
        let id = eframe::egui::Id::new(SELECT_ID);
        let v: Option<String> = d.get_temp(id);
        if v.is_some() {
            d.remove::<String>(id);
        }
        v
    })
}
