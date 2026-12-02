//! A real-machine check without a window: start the collectors, wait for the first readings, print what each one found.
//!   cargo run -p nemo-monitor-core --example dump
//! Used by docs/AUDIT.md: every row there that says "real machine" was read from this output.

use nemo_monitor_core::data;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn main() {
    let shared: data::SharedRef = Arc::new(Mutex::new(data::Shared::default()));
    data::spawn(shared.clone(), None);
    std::thread::sleep(Duration::from_secs(8));
    let g = shared.lock().unwrap();
    match &g.snap {
        Some(s) => {
            println!("cpu: {:.1} % over {} cores, {} MHz, {}", s.cpu_total, s.cores.len(), s.cpu_freq_mhz, s.cpu_brand);
            println!("memory: {} of {} MiB used, swap {} of {} MiB", s.mem_used >> 20, s.mem_total >> 20, s.swap_used >> 20, s.swap_total >> 20);
            println!("processes: {}", s.procs.len());
            println!("disks: {}", s.disks.iter().map(|d| format!("{} {} GiB", d.mount, d.total >> 30)).collect::<Vec<_>>().join(", "));
            println!("disk io: {} B/s read, {} B/s write", s.disk_read_bps, s.disk_write_bps);
            println!("network: {} interfaces, {} B/s down, {} B/s up", s.nets.len(), s.net_rx_bps, s.net_tx_bps);
            println!("load: {:.2} {:.2} {:.2}, uptime {} s, {} {}", s.load.0, s.load.1, s.load.2, s.uptime, s.os, s.kernel);
        }
        None => println!("no readings yet (the first sample did not arrive)"),
    }
    let sl = &g.slow;
    println!("slow readings ready: {}", sl.ready);
    println!("vm: {}", sl.vm.as_ref().map(|v| format!("free {} active {} swapins {} swapouts {}", v.free, v.active, v.swapins, v.swapouts)).unwrap_or_else(|| "none".into()));
    println!("battery: {}", sl.battery.as_ref().map(|b| format!("{:?} % {} cycles {:?} {} {}", b.percent, b.state, b.cycles, b.condition, b.max_capacity)).unwrap_or_else(|| "none".into()));
    println!("speed limit: {:?}", sl.speed_limit);
    println!("drives: {}", sl.drives.iter().map(|d| format!("{} smart={:?}", d.device, d.smart)).collect::<Vec<_>>().join(", "));
    println!("connections: {}", sl.conns.len());
    println!("startup items: {}", sl.startup.len());
    println!("crashes found: {}", sl.crashes.len());
    println!("hardware: {:?}", sl.hardware);
}
