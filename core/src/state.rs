//! Shared UI state: tabs and rolling history.

use std::collections::VecDeque;

use crate::data::Snapshot;

/// A specific thing a finding is about, so "Show me" can go to *it* and not just to the page that lists such things. A process is named by its number AND the time it
/// started (numbers are reused), a service by its unit, an application by its name.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Process { pid: u32, start_time: u64, name: String },
    Service { unit: String, user: bool },
    App { name: String },
}

impl Target {
    pub fn tab(&self) -> Tab {
        match self {
            Target::Process { .. } | Target::App { .. } => Tab::Processes,
            Target::Service { .. } => Tab::Startup,
        }
    }
}

/// A page of the monitor. The sidebar shows seven sections; several of these pages are tabs inside one section (see `Section`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Overview,
    Processes,
    // Performance
    Performance,
    Memory,
    Graphics,
    Storage,
    Network,
    Power,
    // Startup & Services
    Startup,
    // History
    Timeline,
    History,
    // Check-up
    Diagnostics,
    Health,
    Details,
    // This computer
    Hardware,
    Settings,
    /// not a page of its own: "Free up space" lives inside Storage; opening it opens Storage with that part expanded
    Cleanup,
}

/// The seven things a person asks for, in the order of the sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Section {
    Overview,
    Processes,
    Performance,
    Startup,
    History,
    Checkup,
    Computer,
}

impl Section {
    pub const ALL: [Section; 7] = [Section::Overview, Section::Processes, Section::Performance, Section::Startup, Section::History, Section::Checkup, Section::Computer];

    pub fn name(self) -> &'static str {
        match self {
            Section::Overview => "Overview",
            Section::Processes => "Processes",
            Section::Performance => "Performance",
            Section::Startup => "Startup & Services",
            Section::History => "History",
            Section::Checkup => "Check-up",
            Section::Computer => "This computer",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Section::Overview => "How your computer is doing, right now",
            Section::Processes => "Everything that is running, and what it is",
            Section::Performance => "Processor, memory, graphics, storage, network and heat",
            Section::Startup => "What starts by itself and keeps running",
            Section::History => "Charts, events and crashes over time",
            Section::Checkup => "Is anything wrong, and what to do about it",
            Section::Computer => "What this computer is made of, and the monitor's settings",
        }
    }

    /// the tabs inside the section, in order (one entry: no tab bar)
    pub fn tabs(self) -> &'static [Tab] {
        match self {
            Section::Overview => &[Tab::Overview],
            Section::Processes => &[Tab::Processes],
            Section::Performance => &[Tab::Performance, Tab::Memory, Tab::Graphics, Tab::Storage, Tab::Network, Tab::Power],
            Section::Startup => &[Tab::Startup],
            Section::History => &[Tab::Timeline, Tab::History],
            Section::Checkup => &[Tab::Diagnostics, Tab::Health, Tab::Details],
            Section::Computer => &[Tab::Hardware, Tab::Settings],
        }
    }

    pub fn home(self) -> Tab {
        self.tabs()[0]
    }
}

impl Tab {
    pub fn section(self) -> Section {
        match self {
            Tab::Overview => Section::Overview,
            Tab::Processes => Section::Processes,
            Tab::Performance | Tab::Memory | Tab::Graphics | Tab::Storage | Tab::Network | Tab::Power | Tab::Cleanup => Section::Performance,
            Tab::Startup => Section::Startup,
            Tab::Timeline | Tab::History => Section::History,
            Tab::Diagnostics | Tab::Health | Tab::Details => Section::Checkup,
            Tab::Hardware | Tab::Settings => Section::Computer,
        }
    }

    /// the page a link to this tab really opens (Cleanup is part of Storage)
    pub fn canonical(self) -> Tab {
        if self == Tab::Cleanup { Tab::Storage } else { self }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Processes => "Processes",
            Tab::Performance => "Processor",
            Tab::Memory => "Memory",
            Tab::Graphics => "Graphics",
            Tab::Storage | Tab::Cleanup => "Storage",
            Tab::Network => "Network",
            Tab::Power => "Power & heat",
            Tab::Startup => "Startup & Services",
            Tab::Timeline => "Charts",
            Tab::History => "Crashes & events",
            Tab::Diagnostics => "Summary",
            Tab::Health => "Desktop",
            Tab::Details => "Readings",
            Tab::Hardware => "Hardware",
            Tab::Settings => "Settings",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Tab::Overview => "How your computer is doing, right now",
            Tab::Processes => "Everything that is running, and what it is",
            Tab::Performance => "How busy the processor is, and what keeps it busy",
            Tab::Memory => "How much memory is used, and whether anything waits for it",
            Tab::Graphics => "The graphics chips: load, memory, heat, and whether the strong one is asleep",
            Tab::Storage | Tab::Cleanup => "Drives, free space, health and activity",
            Tab::Network => "Who is using your internet connection",
            Tab::Power => "Battery, power draw and temperatures",
            Tab::Startup => "What starts by itself and keeps running",
            Tab::Timeline => "A reading over time, with what happened during it",
            Tab::History => "What happened while you were away, and why it crashed",
            Tab::Diagnostics => "A check-up of the whole computer",
            Tab::Health => "How the Nemo desktop is doing, as the desktop says it",
            Tab::Details => "Every reading of the machine, with where it comes from",
            Tab::Hardware => "What this computer is made of",
            Tab::Settings => "How long to keep the history, the network test",
        }
    }
}

#[cfg(test)]
mod nav_tests {
    use super::*;

    #[test]
    fn every_page_belongs_to_exactly_one_section_and_is_reachable() {
        let all = [Tab::Overview, Tab::Processes, Tab::Performance, Tab::Memory, Tab::Graphics, Tab::Storage, Tab::Network, Tab::Power, Tab::Startup, Tab::Timeline, Tab::History, Tab::Diagnostics, Tab::Health, Tab::Details, Tab::Hardware, Tab::Settings];
        for t in all {
            let n = Section::ALL.iter().filter(|s| s.tabs().contains(&t)).count();
            assert_eq!(n, 1, "{t:?} is in {n} sections");
            assert!(t.section().tabs().contains(&t));
        }
        assert_eq!(Section::ALL.len(), 7, "the sidebar has seven entries");
        assert_eq!(Tab::Cleanup.canonical(), Tab::Storage);
        assert_eq!(Tab::Cleanup.section(), Section::Performance);
        for s in Section::ALL {
            assert!(!s.tabs().is_empty());
            assert_eq!(s.home().section(), s);
        }
    }
}

pub const HISTORY_LEN: usize = 300;

#[derive(Default)]
pub struct History {
    pub cpu: VecDeque<f32>,
    pub mem: VecDeque<f32>,
    pub swap: VecDeque<f32>,
    /// bytes per second swapped out, per sample (0 when the system does not say)
    pub swap_out: VecDeque<f32>,
    /// memory pressure, "some" in percent, per sample
    pub psi_some: VecDeque<f32>,
    pub disk_r: VecDeque<f32>,
    pub disk_w: VecDeque<f32>,
    pub net_rx: VecDeque<f32>,
    pub net_tx: VecDeque<f32>,
    pub load1: VecDeque<f32>,
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY_LEN {
        q.pop_front();
    }
    q.push_back(v);
}

impl History {
    pub fn push(&mut self, s: &Snapshot) {
        push(&mut self.cpu, s.cpu_total);
        push(&mut self.mem, if s.mem_total > 0 { s.mem_used as f32 * 100.0 / s.mem_total as f32 } else { 0.0 });
        push(&mut self.swap, s.swap_used as f32);
        push(&mut self.swap_out, s.swap_out_bps.unwrap_or(0) as f32);
        push(&mut self.psi_some, s.psi_mem.map(|p| p.0).unwrap_or(0.0));
        push(&mut self.disk_r, s.disk_read_bps as f32);
        push(&mut self.disk_w, s.disk_write_bps as f32);
        push(&mut self.net_rx, s.net_rx_bps as f32);
        push(&mut self.net_tx, s.net_tx_bps as f32);
        push(&mut self.load1, s.load.0 as f32);
    }

    /// Average of the last `n` samples.
    pub fn avg(q: &VecDeque<f32>, n: usize) -> f32 {
        let k = q.len().min(n);
        if k == 0 {
            return 0.0;
        }
        q.iter().rev().take(k).sum::<f32>() / k as f32
    }

    pub fn max_of(q: &VecDeque<f32>, floor: f32) -> f32 {
        q.iter().cloned().fold(floor, f32::max)
    }
}

/// min / mean / max / 95th percentile / last of a series.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub min: f32,
    pub mean: f32,
    pub max: f32,
    pub p95: f32,
    pub last: f32,
}

pub fn stats(q: &VecDeque<f32>, window: usize) -> Stats {
    let v: Vec<f32> = q.iter().rev().take(window).cloned().collect();
    if v.is_empty() {
        return Stats::default();
    }
    let mut s = v.clone();
    s.sort_by(|a, b| a.total_cmp(b));
    let p95 = s[((s.len() as f32 * 0.95).ceil() as usize).clamp(1, s.len()) - 1];
    Stats { min: s[0], mean: v.iter().sum::<f32>() / v.len() as f32, max: *s.last().unwrap(), p95, last: v[0] }
}
