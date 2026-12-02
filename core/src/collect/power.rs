//! Battery and power: the charge, the **measured draw** and the runtime estimated from it, wear against the design capacity, cycles, the AC adapter and
//! the platform profile. Linux has no per-process watts and none are shown: the total draw is what the battery reports, and the runtime is an estimate
//! said to be one (from the draw at this moment).

use super::slug;
use crate::metric::{from_state, Fs, Metric, Unit};

fn battery_names(fs: &Fs) -> Vec<String> {
    fs.list("sys/class/power_supply").into_iter().filter(|n| fs.read(&format!("sys/class/power_supply/{n}/type")).is_ok_and(|t| t == "Battery")).collect()
}

/// the draw in watts from what a battery reports: power_now (µW), or current_now (µA) times voltage_now (µV)
pub fn draw_w(power_uw: Option<f64>, current_ua: Option<f64>, voltage_uv: Option<f64>) -> Option<f64> {
    match (power_uw, current_ua, voltage_uv) {
        (Some(p), _, _) if p > 0.0 => Some(p / 1e6),
        (_, Some(c), Some(v)) if c > 0.0 && v > 0.0 => Some(c / 1e6 * v / 1e6),
        _ => None,
    }
}

/// minutes left on the battery at this draw, or to full while charging; None when the draw is unknown or zero
pub fn minutes(energy_now_wh: f64, energy_full_wh: f64, draw_w: f64, status: &str) -> Option<f64> {
    if draw_w <= 0.01 {
        return None;
    }
    match status {
        "Discharging" => Some(energy_now_wh / draw_w * 60.0),
        "Charging" => Some((energy_full_wh - energy_now_wh).max(0.0) / draw_w * 60.0),
        _ => None,
    }
}

pub fn collect(fs: &Fs, at: u64) -> Vec<Metric> {
    let mut v = vec![];
    let names = battery_names(fs);
    if names.is_empty() {
        v.push(Metric::gone("bat.percent", "Battery", Unit::Percent, "power_supply", "this computer has no battery", at));
    }
    for (i, b) in names.iter().enumerate() {
        let p = |f: &str| format!("sys/class/power_supply/{b}/{f}");
        let id = |w: &str| if i == 0 { format!("bat.{w}") } else { format!("bat.{}.{w}", slug(b)) };
        let src = format!("power_supply/{b}");
        let status = fs.read(&p("status")).unwrap_or_default();
        if let Ok(c) = fs.num(&p("capacity")) {
            v.push(Metric::ok(id("percent"), "Battery charge", c, Unit::Percent, format!("{src}/capacity"), at));
        }
        if !status.is_empty() {
            v.push(Metric::word(id("status"), "Battery state", status.to_lowercase(), format!("{src}/status"), at));
        }
        // energy in Wh (energy_*), or charge in Ah times the design voltage when only charge_* exist
        let volt = fs.num(&p("voltage_now")).ok();
        let wh = |name: &str, cname: &str| fs.num(&p(name)).map(|x| x / 1e6).ok().or_else(|| Some(fs.num(&p(cname)).ok()? / 1e6 * volt? / 1e6));
        let (now, full, design) = (wh("energy_now", "charge_now"), wh("energy_full", "charge_full"), wh("energy_full_design", "charge_full_design"));
        if let Some(x) = now {
            v.push(Metric::ok(id("energy_wh"), "Energy in the battery", x, Unit::WattHour, format!("{src}/energy_now"), at));
        }
        if let Some(x) = full {
            v.push(Metric::ok(id("full_wh"), "Energy when full", x, Unit::WattHour, format!("{src}/energy_full"), at));
        }
        if let Some(x) = design {
            v.push(Metric::ok(id("design_wh"), "Energy when new", x, Unit::WattHour, format!("{src}/energy_full_design"), at));
        }
        if let (Some(f), Some(d)) = (full, design) {
            if d > 0.0 {
                v.push(Metric::ok(id("wear_pct"), "Battery wear (capacity lost)", (100.0 * (1.0 - f / d)).max(0.0), Unit::Percent, format!("{src}/energy_full ÷ energy_full_design"), at));
            }
        }
        // the draw
        let w = draw_w(fs.num(&p("power_now")).ok(), fs.num(&p("current_now")).ok(), volt);
        match w {
            Some(w) if status == "Discharging" || status == "Charging" => {
                let label = if status == "Charging" { "Charging power" } else { "Power the computer draws" };
                v.push(Metric::ok(id("power_w"), label, w, Unit::Watt, format!("{src}/power_now"), at));
                if let (Some(n), Some(f)) = (now, full) {
                    if let Some(m) = minutes(n, f, w, &status) {
                        let (mid, mlabel) = if status == "Charging" { ("to_full_min", "Time to full, at this charging power") } else { ("runtime_min", "Time left, at the power drawn right now") };
                        v.push(Metric::ok(id(mid), mlabel, m, Unit::Minutes, "estimated from energy ÷ power", at).estimated());
                    }
                }
            }
            _ => v.push(Metric::gone(id("power_w"), "Power the computer draws", Unit::Watt, format!("{src}/power_now"), if status == "Full" || status == "Not charging" { "the battery is not being used or charged right now" } else { "this battery does not report its power" }, at)),
        }
        match fs.num(&p("cycle_count")) {
            Ok(c) if c > 0.0 => v.push(Metric::ok(id("cycles"), "Charge cycles", c, Unit::Count, format!("{src}/cycle_count"), at)),
            Ok(_) => v.push(Metric::gone(id("cycles"), "Charge cycles", Unit::Count, format!("{src}/cycle_count"), "this battery reports 0: it does not count cycles", at)),
            Err(st) => v.push(from_state(id("cycles"), "Charge cycles", Unit::Count, &format!("{src}/cycle_count"), st, at)),
        }
        if let Ok(t) = fs.num(&p("charge_control_end_threshold")) {
            v.push(Metric::ok(id("charge_limit"), "Charge limit set", t, Unit::Percent, format!("{src}/charge_control_end_threshold"), at));
        }
    }
    // the adapter
    for n in fs.list("sys/class/power_supply") {
        if fs.read(&format!("sys/class/power_supply/{n}/type")).is_ok_and(|t| t == "Mains") {
            if let Ok(o) = fs.num(&format!("sys/class/power_supply/{n}/online")) {
                v.push(Metric::ok("ac.online", "Plugged in", o, Unit::Flag, format!("power_supply/{n}/online"), at));
                break;
            }
        }
    }
    match fs.read("sys/firmware/acpi/platform_profile") {
        Ok(p) => v.push(Metric::word("platform.profile", "Power profile", p, "firmware/acpi/platform_profile", at)),
        Err(st) => v.push(from_state("platform.profile", "Power profile", Unit::Text, "firmware/acpi/platform_profile", st, at)),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    fn laptop(status: &str, extra: &[(&'static str, &'static str)]) -> crate::metric::Fs {
        let st: &'static str = Box::leak(format!("{status}\n").into_boxed_str());
        let mut f = vec![
            ("sys/class/power_supply/BAT0/type", "Battery\n"),
            ("sys/class/power_supply/BAT0/status", st),
            ("sys/class/power_supply/BAT0/capacity", "71\n"),
            ("sys/class/power_supply/BAT0/power_now", "11752000\n"),
            ("sys/class/power_supply/BAT0/energy_now", "53105000\n"),
            ("sys/class/power_supply/BAT0/energy_full", "74795000\n"),
            ("sys/class/power_supply/BAT0/energy_full_design", "90005000\n"),
            ("sys/class/power_supply/BAT0/voltage_now", "15522000\n"),
            ("sys/class/power_supply/BAT0/cycle_count", "0\n"),
            ("sys/class/power_supply/ADP0/type", "Mains\n"),
            ("sys/class/power_supply/ADP0/online", "0\n"),
            ("sys/firmware/acpi/platform_profile", "balanced\n"),
        ];
        f.extend_from_slice(extra);
        tree("pow", &f)
    }
    fn get<'a>(v: &'a [Metric], id: &str) -> &'a Metric {
        v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}: {:?}", v.iter().map(|m| &m.id).collect::<Vec<_>>()))
    }

    #[test]
    fn this_laptops_battery_reads_with_draw_runtime_and_wear() {
        let v = collect(&laptop("Discharging", &[]), 1);
        assert_eq!(get(&v, "bat.percent").value, Some(71.0));
        assert_eq!(get(&v, "bat.status").text.as_deref(), Some("discharging"));
        assert!((get(&v, "bat.power_w").value.unwrap() - 11.752).abs() < 1e-9);
        // 53.105 Wh at 11.752 W is about 271 minutes
        assert!((get(&v, "bat.runtime_min").value.unwrap() - 271.1).abs() < 0.5);
        assert_eq!(get(&v, "bat.runtime_min").kind, crate::metric::Kind::Estimated, "a runtime is an estimate and says so");
        assert!((get(&v, "bat.wear_pct").value.unwrap() - 16.9).abs() < 0.1, "74.795 of 90.005 Wh");
        assert_eq!(get(&v, "ac.online").value, Some(0.0));
        assert_eq!(get(&v, "platform.profile").text.as_deref(), Some("balanced"));
    }

    #[test]
    fn a_battery_that_reports_zero_cycles_says_it_does_not_count_them() {
        let m = get(&collect(&laptop("Discharging", &[]), 1), "bat.cycles").clone();
        assert_eq!(m.value, None, "0 cycles is not a real count");
        assert!(m.shown().contains("does not count"), "{}", m.shown());
        let v = collect(&laptop("Discharging", &[("sys/class/power_supply/BAT0/cycle_count", "212\n")]), 1);
        assert_eq!(get(&v, "bat.cycles").value, Some(212.0));
    }

    #[test]
    fn charging_gives_the_time_to_full_and_full_gives_no_draw() {
        let v = collect(&laptop("Charging", &[]), 1);
        let m = get(&v, "bat.to_full_min");
        assert!((m.value.unwrap() - (74.795 - 53.105) / 11.752 * 60.0).abs() < 0.5);
        let full = collect(&laptop("Full", &[]), 1);
        assert!(get(&full, "bat.power_w").value.is_none(), "a full battery draws nothing from itself: no reading, not 0 W");
        assert!(full.iter().all(|m| m.id != "bat.runtime_min"));
    }

    #[test]
    fn current_times_voltage_stands_in_when_power_is_not_reported() {
        assert_eq!(draw_w(Some(10_000_000.0), None, None), Some(10.0));
        assert_eq!(draw_w(None, Some(1_000_000.0), Some(12_000_000.0)), Some(12.0));
        assert_eq!(draw_w(Some(0.0), None, None), None);
        assert_eq!(draw_w(None, None, None), None);
        assert_eq!(minutes(30.0, 60.0, 0.0, "Discharging"), None);
        assert_eq!(minutes(30.0, 60.0, 15.0, "Discharging"), Some(120.0));
        assert_eq!(minutes(30.0, 60.0, 15.0, "Unknown"), None);
    }

    #[test]
    fn a_desktop_says_it_has_no_battery() {
        let v = collect(&tree("pow2", &[]), 1);
        assert!(v.iter().any(|m| m.id == "bat.percent" && !m.is_ok() && m.shown().contains("no battery")));
    }
}
