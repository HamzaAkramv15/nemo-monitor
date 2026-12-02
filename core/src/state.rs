//! Shared UI state: tabs and rolling history.

use std::collections::VecDeque;

use crate::data::Snapshot;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Overview,
    Health,
    Details,
    Timeline,
    Investigate,
    Hardware,
    Settings,
    Processes,
    Performance,
    Startup,
    Storage,
    Network,
    Cleanup,
    History,
    Diagnostics,
}

impl Tab {
    pub const ALL: [Tab; 15] = [
        Tab::Overview,
        Tab::Health,
        Tab::Processes,
        Tab::Performance,
        Tab::Details,
        Tab::Timeline,
        Tab::Investigate,
        Tab::Startup,
        Tab::Storage,
        Tab::Network,
        Tab::Hardware,
        Tab::Cleanup,
        Tab::History,
        Tab::Diagnostics,
        Tab::Settings,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Health => "Health",
            Tab::Details => "Details",
            Tab::Timeline => "Timeline",
            Tab::Investigate => "Investigate",
            Tab::Hardware => "Hardware",
            Tab::Settings => "Settings",
            Tab::Processes => "Processes",
            Tab::Performance => "Performance",
            Tab::Startup => "Startup & Services",
            Tab::Storage => "Storage",
            Tab::Network => "Network",
            Tab::Cleanup => "Cleanup",
            Tab::History => "History",
            Tab::Diagnostics => "Diagnostics",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Tab::Overview => "How your computer is doing, right now",
            Tab::Health => "How the desktop is doing, as the desktop says it",
            Tab::Details => "Every reading of the machine, with where it comes from",
            Tab::Timeline => "Readings and events on one axis",
            Tab::Investigate => "Ask why: slow, hot, battery, memory, disk, start, network, crashes",
            Tab::Hardware => "What this computer is made of",
            Tab::Settings => "History, how long to keep it, the network test",
            Tab::Processes => "Everything that is running, and what it is",
            Tab::Performance => "Processor, memory and power over time",
            Tab::Startup => "What starts by itself and keeps running",
            Tab::Storage => "Drives, free space, health and activity",
            Tab::Network => "Who is using your internet connection",
            Tab::Cleanup => "Find big files, duplicates and safe things to clear",
            Tab::History => "What happened while you were away, and why it crashed",
            Tab::Diagnostics => "A check-up of the whole device",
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
