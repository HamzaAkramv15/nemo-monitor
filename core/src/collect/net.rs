//! Network: errors, drops, the link going up and down (carrier changes), the interface state, and, only when the person names a host, packet loss and
//! round-trip time from a few pings. Per-process bandwidth does not exist without capturing packets and is not shown: connections per process are the honest substitute.

use super::slug;
use crate::metric::{from_state, Fs, Metric, Unit};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counters {
    pub rx_bytes: u64,
    pub rx_errs: u64,
    pub rx_drop: u64,
    pub tx_bytes: u64,
    pub tx_errs: u64,
    pub tx_drop: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub at_ms: u64,
    pub ifs: HashMap<String, Counters>,
}

/// `/proc/net/dev`
pub fn parse_netdev(t: &str) -> HashMap<String, Counters> {
    let mut m = HashMap::new();
    for l in t.lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if f.len() < 12 {
            continue;
        }
        m.insert(name.trim().to_string(), Counters { rx_bytes: f[0], rx_errs: f[2], rx_drop: f[3], tx_bytes: f[8], tx_errs: f[10], tx_drop: f[11] });
    }
    m
}

/// (loss percent, average round trip in ms) from the summary lines of `ping`
pub fn parse_ping(t: &str) -> Option<(f64, Option<f64>)> {
    let loss = t.lines().find(|l| l.contains("packet loss"))?.split(',').find(|x| x.contains("packet loss"))?.trim().split('%').next()?.trim().parse::<f64>().ok()?;
    let rtt = t.lines().find(|l| l.contains("min/avg/max")).and_then(|l| l.split('=').nth(1)).and_then(|x| x.trim().split('/').nth(1)).and_then(|x| x.parse::<f64>().ok());
    Some((loss, rtt))
}

pub fn collect(fs: &Fs, prev: Option<&Raw>, at: u64) -> (Vec<Metric>, Raw) {
    let mut v = vec![];
    let Ok(text) = fs.read("proc/net/dev") else {
        return (vec![from_state("net.errors", "Network errors", Unit::Count, "proc/net/dev", crate::metric::State::Unavailable("this machine has no /proc/net/dev".into()), at)], Raw { at_ms: at, ifs: HashMap::new() });
    };
    let now = parse_netdev(&text);
    for (name, c) in now.iter().filter(|(n, _)| n.as_str() != "lo") {
        let id = |w: &str| format!("net.{}.{w}", slug(name));
        let state = fs.read(&format!("sys/class/net/{name}/operstate")).unwrap_or_default();
        if !state.is_empty() {
            v.push(Metric::word(id("state"), format!("{name} · link"), state, "sys/class/net/operstate", at));
        }
        if let Ok(n) = fs.num(&format!("sys/class/net/{name}/carrier_changes")) {
            v.push(Metric::ok(id("carrier_changes"), format!("{name} · link went up or down (since boot)"), n, Unit::Count, "sys/class/net/carrier_changes", at));
        }
        v.push(Metric::ok(id("errors"), format!("{name} · errors (since boot)"), (c.rx_errs + c.tx_errs) as f64, Unit::Count, "proc/net/dev", at));
        v.push(Metric::ok(id("drops"), format!("{name} · dropped packets (since boot)"), (c.rx_drop + c.tx_drop) as f64, Unit::Count, "proc/net/dev", at));
        if let Some(p) = prev.and_then(|p| p.ifs.get(name).map(|o| (o, at.saturating_sub(p.at_ms)))).filter(|(_, dt)| *dt > 0) {
            let s = p.1 as f64 / 1000.0;
            v.push(Metric::ok(id("rx_bps"), format!("{name} · received"), c.rx_bytes.saturating_sub(p.0.rx_bytes) as f64 / s, Unit::BytesPerSec, "proc/net/dev", at));
            v.push(Metric::ok(id("tx_bps"), format!("{name} · sent"), c.tx_bytes.saturating_sub(p.0.tx_bytes) as f64 / s, Unit::BytesPerSec, "proc/net/dev", at));
        }
    }
    (v, Raw { at_ms: at, ifs: now })
}

/// three pings to a host the person chose; the result is two metrics, or one unavailable one when `ping` is missing
pub fn ping(host: &str, at: u64) -> Vec<Metric> {
    // only a plain host name or address: nothing a shell or an option could take as something else
    if host.is_empty() || host.starts_with('-') || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == ':' || c == '-') {
        return vec![];
    }
    let o = std::process::Command::new("ping").args(["-c", "3", "-W", "1", "-q", host]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    match o.ok().and_then(|o| parse_ping(&String::from_utf8_lossy(&o.stdout))) {
        Some((loss, rtt)) => {
            let mut v = vec![Metric::ok("net.ping.loss_pct", format!("Packets lost to {host}"), loss, Unit::Percent, "ping", at)];
            if let Some(r) = rtt {
                v.push(Metric::ok("net.ping.rtt_ms", format!("Round trip to {host}"), r, Unit::Millis, "ping", at));
            }
            v
        }
        None => vec![Metric::gone("net.ping.loss_pct", format!("Packets lost to {host}"), Unit::Percent, "ping", "ping is not installed or the host did not answer at all", at)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    const DEV: &str = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0\n wlan0: 5000 50 2 3 0 0 0 0 2000 20 1 4 0 0 0 0\n";

    #[test]
    fn counters_are_parsed_per_interface() {
        let m = parse_netdev(DEV);
        assert_eq!(m["wlan0"], Counters { rx_bytes: 5000, rx_errs: 2, rx_drop: 3, tx_bytes: 2000, tx_errs: 1, tx_drop: 4 });
        assert!(parse_netdev("").is_empty() && parse_netdev("garbage\nmore\nno colon here").is_empty());
    }

    #[test]
    fn errors_drops_flaps_and_rates_come_out_and_loopback_is_left_out() {
        let a = tree("net1", &[("proc/net/dev", DEV), ("sys/class/net/wlan0/operstate", "up\n"), ("sys/class/net/wlan0/carrier_changes", "6\n")]);
        let (v, raw) = collect(&a, None, 1000);
        let g = |id: &str| v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}")).clone();
        assert_eq!(g("net.wlan0.errors").value, Some(3.0));
        assert_eq!(g("net.wlan0.drops").value, Some(7.0));
        assert_eq!(g("net.wlan0.carrier_changes").value, Some(6.0));
        assert_eq!(g("net.wlan0.state").text.as_deref(), Some("up"));
        assert!(v.iter().all(|m| !m.id.contains(".lo.")));
        let b = tree("net2", &[("proc/net/dev", &DEV.replace("5000 50", "9000 50"))]);
        let (v2, _) = collect(&b, Some(&raw), 3000);
        assert_eq!(v2.iter().find(|m| m.id == "net.wlan0.rx_bps").unwrap().value, Some(2000.0), "4000 bytes in 2 s");
    }

    #[test]
    fn ping_summaries_are_read_and_a_host_with_odd_characters_is_never_run() {
        let ok = "3 packets transmitted, 3 received, 0% packet loss, time 2003ms\nrtt min/avg/max/mdev = 11.1/12.5/14.0/1.2 ms\n";
        assert_eq!(parse_ping(ok), Some((0.0, Some(12.5))));
        assert_eq!(parse_ping("3 packets transmitted, 0 received, 100% packet loss, time 2050ms\n"), Some((100.0, None)));
        assert_eq!(parse_ping("nonsense"), None);
        for bad in ["", "-f", "a b", "x;rm -rf", "$(id)", "host\nname"] {
            assert!(ping(bad, 1).is_empty(), "{bad:?} must not be run");
        }
    }

    #[test]
    fn a_machine_without_proc_net_dev_says_so() {
        let (v, _) = collect(&tree("net3", &[]), None, 1);
        assert_eq!(v.len(), 1);
        assert!(!v[0].is_ok());
    }
}
