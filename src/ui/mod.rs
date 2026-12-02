pub mod cleanup;
pub mod diagnostics;
pub mod health;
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
}

/// A tab asks to be switched by setting this.
pub type Goto = Option<Tab>;

/// One-shot requests from any screen to the app shell (analysis windows, reports).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Req {
    Why,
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
