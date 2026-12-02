//! Network: traffic, interfaces and who is talking to the internet.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};

use super::Ctx;
use crate::level::{self, Level};
use crate::state::History;
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct NetState {
    pub window: usize,
    pub probe: Arc<Mutex<Option<Result<u128, String>>>>,
    pub probing: bool,
    pub filter: String,
    pub sort: (usize, bool),
}

fn endpoint(e: &str) -> (String, String) {
    match e.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.to_string()),
        None => (e.to_string(), String::new()),
    }
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut NetState) {
    let (s, level) = (c.snap, c.level);
    if st.window == 0 {
        st.window = 120;
    }
    about(
        ui,
        level,
        "Your connection",
        "This shows how much data is coming into and going out of your computer, and which apps are using the internet. Downloading brings data in; uploading (like sending a photo or backing up) sends it out.",
        "Rates are summed over your active network interfaces (Wi-Fi, Ethernet). The connections list shows which process has an open link to which remote address and what kind of service it is, based on the port.",
        "Interface counters (/sys/class/net, bytes and errors) differenced each second; connections from the socket table (TCP states, UDP sockets, listeners). Remote hosts are shown as IPs; no reverse DNS is performed.",
    );
    ui.add_space(8.0);

    card(ui, |ui| {
        ui.horizontal(|ui| {
            let f = |v: u64| if level == Level::Advanced { level::bits_rate(v) } else { level::rate(v) };
            stat(ui, level.pick("Downloading", "Download", "Receive (RX)"), &f(s.net_rx_bps), c_cyan());
            ui.add_space(30.0);
            stat(ui, level.pick("Uploading", "Upload", "Transmit (TX)"), &f(s.net_tx_bps), c_good());
            ui.add_space(30.0);
            let rx: u64 = s.nets.iter().filter(|n| !n.name.starts_with("lo")).map(|n| n.rx_total).sum();
            let tx: u64 = s.nets.iter().filter(|n| !n.name.starts_with("lo")).map(|n| n.tx_total).sum();
            stat(ui, level.pick("Since the computer started", "Total since boot", "Total since boot (RX/TX)"), &format!("{} / {}", level::bytes(rx), level::bytes(tx)), c_text());
        });
        ui.add_space(6.0);
        let max = History::max_of(&c.hist.net_rx, 50_000.0).max(History::max_of(&c.hist.net_tx, 50_000.0)) * 1.15;
        line_chart(ui, &[Series { data: &c.hist.net_rx, color: c_cyan(), name: "Download" }, Series { data: &c.hist.net_tx, color: c_good(), name: "Upload" }], max, 170.0, st.window, &|v| if level == Level::Advanced { level::bits_rate(v as u64) } else { level::rate(v as u64) });
    });
    ui.add_space(10.0);

    net_apps_card(ui, c);
    ui.add_space(S3);

    // Connectivity test (user-triggered only: it contacts an external server).
    card(ui, |ui| {
        title(ui, level.pick("Is my internet working?", "Connection test", "TCP connect latency"));
        ui.horizontal(|ui| {
            if ui.add_enabled(!st.probing, egui::Button::new(crate::i18n::tr("Run test"))).clicked() {
                st.probing = true;
                *st.probe.lock().unwrap() = None;
                let slot = st.probe.clone();
                std::thread::spawn(move || {
                    use std::net::{SocketAddr, TcpStream};
                    let t = Instant::now();
                    let addr: SocketAddr = "1.1.1.1:443".parse().unwrap();
                    let r = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map(|_| t.elapsed().as_millis()).map_err(|e| e.to_string());
                    *slot.lock().unwrap() = Some(r);
                });
            }
            let res = st.probe.lock().unwrap().clone();
            match res {
                Some(Ok(ms)) => {
                    st.probing = false;
                    let (word, col) = if ms < 60 { ("Excellent", c_good()) } else if ms < 150 { ("Good", c_good()) } else if ms < 400 { ("Slow", c_warn()) } else { ("Very slow", c_bad()) };
                    ui.label(RichText::new(format!("{} - {} ms", word, ms)).color(col).strong());
                }
                Some(Err(e)) => {
                    st.probing = false;
                    ui.label(RichText::new(level.pick("Could not reach the internet.", "Connection failed.", &format!("connect() failed: {}", e))).color(c_bad()));
                }
                None => {
                    if st.probing {
                        dim(ui, "Testing...");
                    } else {
                        dim(ui, level.pick("Checks whether a well-known server answers.", "Opens one connection to Cloudflare (1.1.1.1:443) and times it.", "TcpStream::connect_timeout to 1.1.1.1:443 (4 s). Only runs when you press the button."));
                    }
                }
            }
        });
    });
    ui.add_space(10.0);

    if level == Level::Advanced {
        net_advanced(ui, c, st);
        return;
    }

    // Interfaces
    card(ui, |ui| {
        title(ui, level.pick("Connections to the network", "Network interfaces", "Interfaces"));
        let mut any = false;
        let mut ifs: Vec<&crate::data::NetIf> = s.nets.iter().filter(|n| !n.ips.is_empty() && !n.name.starts_with("lo")).collect();
        ifs.sort_by_key(|n| (n.name.starts_with("tun") || n.name.starts_with("wg"), n.name.clone()));
        for n in ifs {
            any = true;
            ui.horizontal(|ui| {
                ui.label(RichText::new(match (level, n.name.as_str()) {
                    (Level::Beginner, x) if x.starts_with("wl") => format!("Wi-Fi ({})", x),
                    (Level::Beginner, x) if x.starts_with("en") || x.starts_with("eth") => format!("Network cable ({})", x),
                    (Level::Beginner, x) if x.starts_with("tun") || x.starts_with("wg") || x.starts_with("tailscale") => format!("Private tunnel / VPN ({})", x),
                    _ => n.name.clone(),
                }).strong());
                pill(ui, "Connected", c_good());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("down {} · up {}", level::rate(n.rx_bps), level::rate(n.tx_bps)));
                });
            });
            if level != Level::Beginner {
                dim(ui, crate::i18n::trf("Address {}", &[&n.ips.iter().take(3).cloned().collect::<Vec<_>>().join(", ")]));
            }
            if level == Level::Advanced {
                dim(ui, format!("MAC {} · errors in/out {}/{} · total {} / {}", n.mac, n.rx_err, n.tx_err, level::bytes(n.rx_total), level::bytes(n.tx_total)));
            }
        }
        if !any {
            dim(ui, "No active connection found.");
        }
    });
    ui.add_space(10.0);

    // Connections by app
    card(ui, |ui| {
        title(ui, level.pick("Which apps are using the internet?", "Connections by app", "Sockets by process"));
        if c.slow.net_apps.is_empty() {
            dim(ui, crate::i18n::tr("How fast each app downloads or uploads cannot be measured on Linux without special privileges, so none is shown. This list shows which apps have connections open."));
        }
        if !c.slow.ready {
            dim(ui, "Looking...");
            return;
        }
        let mut by: BTreeMap<String, Vec<&crate::data::Conn>> = BTreeMap::new();
        for cn in &c.slow.conns {
            by.entry(cn.process.clone()).or_default().push(cn);
        }
        let mut apps: Vec<(String, Vec<&crate::data::Conn>)> = by.into_iter().collect();
        apps.sort_by_key(|(_, v)| std::cmp::Reverse(v.iter().filter(|c| c.state == "ESTABLISHED").count()));
        if apps.is_empty() {
            dim(ui, "No open connections were visible. Only your own processes can be listed without administrator rights.");
        }
        for (name, conns) in apps.iter().take(if level == Level::Beginner { 8 } else { 30 }) {
            let est = conns.iter().filter(|c| c.state == "ESTABLISHED").count();
            let listen = conns.iter().filter(|c| c.state == "LISTEN").count();
            egui::CollapsingHeader::new(RichText::new(format!(
                "{}  -  {}",
                name,
                match level {
                    Level::Beginner => if est > 0 { format!("talking to {} place(s) online", est) } else if listen > 0 { "waiting for connections".to_string() } else { "idle".to_string() },
                    _ => format!("{} established, {} listening, {} total", est, listen, conns.len()),
                }
            )))
            .id_salt(name)
            .show(ui, |ui| {
                for cn in conns.iter().take(25) {
                    let (rh, rp) = endpoint(&cn.remote);
                    let svc = level::port_name(&rp).map(|s| format!(" ({})", s)).unwrap_or_default();
                    match level {
                        Level::Beginner => {
                            if cn.state == "LISTEN" {
                                dim(ui, format!("Waiting for others to connect on port {}", endpoint(&cn.local).1));
                            } else if !cn.remote.is_empty() {
                                ui.label(format!("Connected to {}{}", rh, if svc.is_empty() { String::new() } else { svc }));
                            }
                        }
                        Level::Intermediate => {
                            ui.label(format!("{} {}  ->  {}{}  [{}]", cn.proto, cn.local, cn.remote, svc, cn.state));
                        }
                        Level::Advanced => {
                            ui.label(RichText::new(format!("pid {:<6} {:<4} {} -> {}  {}", cn.pid, cn.proto, cn.local, if cn.remote.is_empty() { "*" } else { &cn.remote }, cn.state)).monospace().size(12.0));
                        }
                    }
                }
            });
        }
    });
}

// ============================================================ ADVANCED extras

use crate::icons::Icon;
use crate::table::{self, Cell, Col, Row};

fn net_advanced(ui: &mut Ui, c: &Ctx, st: &mut NetState) {
    let s = c.snap;
    net_apps_card(ui, c);
    if c.slow.net_apps.is_empty() {
        dim(ui, crate::i18n::tr("Per-process network rates are not available on Linux without special privileges. The sockets by process are listed on the Network page at technical level."));
    }
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Performance, "Throughput statistics");
        columns(ui, 2, |cols| {
            cols[0].label(RichText::new(crate::i18n::tr("Receive")).strong());
            stats_row(&mut cols[0], &c.hist.net_rx, st.window, &|v| level::bits_rate(v as u64));
            cols[1].label(RichText::new(crate::i18n::tr("Transmit")).strong());
            stats_row(&mut cols[1], &c.hist.net_tx, st.window, &|v| level::bits_rate(v as u64));
        });
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Network, "Interfaces");
        egui::Grid::new("if_table").num_columns(8).spacing([S4, 5.0]).show(ui, |ui| {
            for h in ["Name", "Addresses", "MAC", "RX/s", "TX/s", "RX total", "TX total", "Errors in/out"] {
                ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
            }
            ui.end_row();
            let mut v: Vec<&crate::data::NetIf> = s.nets.iter().collect();
            v.sort_by_key(|n| (n.ips.is_empty(), n.name.starts_with("utun"), n.name.clone()));
            for n in v {
                ui.label(RichText::new(&n.name).strong());
                ui.label(mono(if n.ips.is_empty() { "-".to_string() } else { n.ips.iter().take(2).cloned().collect::<Vec<_>>().join(", ") }));
                ui.label(mono(&n.mac).color(c_dim()));
                ui.label(mono(level::bits_rate(n.rx_bps)));
                ui.label(mono(level::bits_rate(n.tx_bps)));
                ui.label(mono(level::bytes(n.rx_total)));
                ui.label(mono(level::bytes(n.tx_total)));
                ui.label(mono(format!("{} / {}", n.rx_err, n.tx_err)));
                ui.end_row();
            }
        });
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Processes, "Sockets");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut st.filter).hint_text(crate::i18n::tr("Filter by process, address, state")).desired_width(300.0));
            dim(ui, crate::i18n::trf("{} sockets (your own processes; others need administrator rights)", &[&c.slow.conns.len().to_string()]));
        });
        ui.add_space(S1);
        let q = st.filter.to_lowercase();
        let mut list: Vec<&crate::data::Conn> = c
            .slow
            .conns
            .iter()
            .filter(|x| q.is_empty() || x.process.to_lowercase().contains(&q) || x.local.contains(&q) || x.remote.contains(&q) || x.state.to_lowercase().contains(&q))
            .collect();
        list.sort_by(|a, b| {
            let o = match st.sort.0 {
                0 => a.proto.cmp(&b.proto),
                3 => a.state.cmp(&b.state),
                4 => a.pid.cmp(&b.pid),
                _ => a.process.to_lowercase().cmp(&b.process.to_lowercase()),
            };
            if st.sort.1 { o.reverse() } else { o }
        });
        let cols = [
            Col { title: "Proto", width: 56.0, right: false, help: "TCP or UDP." },
            Col { title: "Local", width: 0.0, right: false, help: "Local address:port." },
            Col { title: "Remote", width: 0.0, right: false, help: "Remote address:port (empty = listening)." },
            Col { title: "State", width: 110.0, right: false, help: "TCP state." },
            Col { title: "PID", width: 64.0, right: true, help: "Owning process ID." },
            Col { title: "Process", width: 140.0, right: false, help: "Owning process." },
            Col { title: "Service", width: 190.0, right: false, help: "Well-known service for the remote (or local) port." },
        ];
        let rows: Vec<Row> = list
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let port = if x.remote.is_empty() { x.local.rsplit(':').next().unwrap_or("") } else { x.remote.rsplit(':').next().unwrap_or("") };
                Row {
                    check: None, id: i as u64,
                    cells: vec![
                        Cell::T(x.proto.clone()),
                        Cell::T(x.local.clone()),
                        Cell::T(if x.remote.is_empty() { "*".into() } else { x.remote.clone() }),
                        Cell::C(x.state.clone(), match x.state.as_str() { "ESTABLISHED" => c_good(), "LISTEN" => c_info(), _ => c_dim() }),
                        Cell::T(x.pid.to_string()),
                        Cell::T(x.process.clone()),
                        Cell::C(level::port_name(port).unwrap_or("").to_string(), c_dim()),
                    ],
                }
            })
            .collect();
        let out = table::table(ui, &cols, &rows, None, st.sort, 340.0);
        if let Some(col) = out.sort_col {
            if st.sort.0 == col { st.sort.1 = !st.sort.1 } else { st.sort = (col, false) }
        }
    });
}

/// Which apps are using the internet: live rates plus today's totals.
fn net_apps_card(ui: &mut Ui, c: &Ctx) {
    let level = c.level;
    // nothing to show means no card: the limitation is said once, where the connections are listed
    let today = c.usage.days.get(&crate::history::today_key()).is_some_and(|d| !d.net.is_empty());
    if c.slow.net_apps.is_empty() && !today {
        return;
    }
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Network, level.pick("Which apps are using the internet?", "Internet use by app", "Network bytes by process"));
        let live = &c.slow.net_apps;
        let mx = live.iter().map(|a| a.rx_bps + a.tx_bps).max().unwrap_or(1).max(1);
        for a in live.iter().take(if level == Level::Beginner { 5 } else { 8 }) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&a.name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(match level {
                        Level::Beginner => RichText::new(if a.rx_bps > a.tx_bps { format!("downloading {}", level::rate(a.rx_bps)) } else { format!("uploading {}", level::rate(a.tx_bps)) }).color(c_dim()),
                        Level::Intermediate => mono(format!("down {}   up {}", level::rate(a.rx_bps), level::rate(a.tx_bps))),
                        Level::Advanced => mono(format!("pid {}  rx {}  tx {}", a.pid, level::bits_rate(a.rx_bps), level::bits_rate(a.tx_bps))),
                    });
                });
            });
            bar(ui, (a.rx_bps + a.tx_bps) as f32 / mx as f32, c_info(), 6.0);
        }
        if let Some(day) = c.usage.days.get(&crate::history::today_key()) {
            if !day.net.is_empty() {
                ui.add_space(S2);
                small_caps(ui, level.pick("Today so far", "Data moved today (down + up)", "Today: bytes down / up"));
                let mut v: Vec<(&String, &(u64, u64))> = day.net.iter().collect();
                v.sort_by_key(|(_, (r, t))| std::cmp::Reverse(r + t));
                for (n, (r, t)) in v.iter().take(6) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(n.as_str()).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(mono(if level == Level::Advanced { format!("{} / {}", level::bytes(*r), level::bytes(*t)) } else { level::bytes(r + t) }));
                        });
                    });
                }
            }
        }
    });
}
