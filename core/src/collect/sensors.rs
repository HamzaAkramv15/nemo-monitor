//! Sensors: temperatures, fans and power from hwmon, and the thermal zones. The name a driver gives is kept (`coretemp`, `nvme`, `asus`): a temperature
//! is never called "the CPU's" unless the driver's own label says so (`Package id 0`, `Tctl`), because guessing which sensor is which is how monitors lie.

use super::slug;
use crate::metric::{Fs, Metric, Unit};

/// every temperature, fan and power reading of hwmon; the thermal zones as well. One unavailable metric when the machine has none at all.
pub fn collect(fs: &Fs, at: u64) -> Vec<Metric> {
    let mut v: Vec<Metric> = vec![];
    let mut seen: std::collections::HashMap<String, u32> = Default::default();
    let mut unique = |base: String| -> String {
        let n = seen.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { base } else { format!("{base}_{n}") }
    };
    for h in fs.list("sys/class/hwmon").into_iter().filter(|n| n.starts_with("hwmon")) {
        let dir = format!("sys/class/hwmon/{h}");
        let chip = fs.read(&format!("{dir}/name")).unwrap_or_else(|_| h.clone());
        for f in fs.list(&dir) {
            let (kind, rest) = if let Some(r) = f.strip_prefix("temp") { ("temp", r) } else if let Some(r) = f.strip_prefix("fan") { ("fan", r) } else if let Some(r) = f.strip_prefix("power") { ("power", r) } else { continue };
            let Some(n) = rest.strip_suffix("_input").or_else(|| (kind == "power").then(|| rest.strip_suffix("_average")).flatten()) else { continue };
            if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let Ok(raw) = fs.num(&format!("{dir}/{f}")) else { continue };
            let label = fs.read(&format!("{dir}/{kind}{n}_label")).unwrap_or_else(|_| format!("{kind}{n}"));
            let (value, unit) = match kind {
                "temp" => (raw / 1000.0, Unit::Celsius),
                "fan" => (raw, Unit::Rpm),
                _ => (raw / 1e6, Unit::Watt),
            };
            // a temperature of 0 or below -40 from a driver is "no sensor behind this pin", not a reading
            if kind == "temp" && !(-40.0..=150.0).contains(&value) || kind == "temp" && value == 0.0 {
                continue;
            }
            let id = unique(format!("{kind}.{}.{}", slug(&chip), slug(&label)));
            v.push(Metric::ok(id, format!("{chip} · {label}"), value, unit, format!("hwmon/{h}/{f}"), at));
        }
    }
    for z in fs.list("sys/class/thermal").into_iter().filter(|n| n.starts_with("thermal_zone")) {
        let ty = fs.read(&format!("sys/class/thermal/{z}/type")).unwrap_or_else(|_| z.clone());
        if let Ok(t) = fs.num(&format!("sys/class/thermal/{z}/temp")) {
            let id = unique(format!("thermal.{}", slug(&ty)));
            v.push(Metric::ok(id, format!("Thermal zone · {ty}"), t / 1000.0, Unit::Celsius, format!("thermal/{z}/temp"), at));
        }
    }
    if v.is_empty() {
        v.push(Metric::gone("sensors", "Sensors", Unit::Celsius, "hwmon, thermal", "this machine exposes no temperature, fan or power sensors", at));
    }
    v
}

/// the CPU package temperature, only when a driver's own label says it is one (`Package id 0` of coretemp, `Tctl`/`Tdie` of k10temp)
pub fn cpu_package(v: &[Metric]) -> Option<&Metric> {
    v.iter().find(|m| m.is_ok() && m.unit == Unit::Celsius && (m.id.starts_with("temp.coretemp.package") || m.id.starts_with("temp.k10temp.tctl") || m.id.starts_with("temp.k10temp.tdie")))
}

/// the hottest temperature among the readings that have a value
pub fn hottest(v: &[Metric]) -> Option<&Metric> {
    v.iter().filter(|m| m.is_ok() && m.unit == Unit::Celsius && m.value.is_some()).max_by(|a, b| a.value.partial_cmp(&b.value).unwrap_or(std::cmp::Ordering::Equal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hottest_reading_ignores_ones_without_a_value() {
        let v = vec![Metric::ok("temp.a", "a", 50.0, Unit::Celsius, "t", 1), Metric::ok("temp.b", "b", 71.0, Unit::Celsius, "t", 1), Metric::gone("temp.c", "c", Unit::Celsius, "t", "x", 1), Metric::ok("fan.x", "f", 9000.0, Unit::Rpm, "t", 1)];
        assert_eq!(hottest(&v).map(|m| m.id.as_str()), Some("temp.b"));
        assert!(hottest(&[]).is_none());
    }
    use crate::collect::tree;

    #[test]
    fn hwmon_chips_keep_their_names_and_labels_and_units_are_converted() {
        let fs = tree(
            "sens1",
            &[
                ("sys/class/hwmon/hwmon9/name", "coretemp\n"),
                ("sys/class/hwmon/hwmon9/temp1_input", "52000\n"),
                ("sys/class/hwmon/hwmon9/temp1_label", "Package id 0\n"),
                ("sys/class/hwmon/hwmon9/temp2_input", "48000\n"),
                ("sys/class/hwmon/hwmon9/temp2_label", "Core 0\n"),
                ("sys/class/hwmon/hwmon5/name", "asus\n"),
                ("sys/class/hwmon/hwmon5/fan1_input", "2400\n"),
                ("sys/class/hwmon/hwmon5/fan1_label", "cpu_fan\n"),
                ("sys/class/hwmon/hwmon2/name", "BAT0\n"),
                ("sys/class/hwmon/hwmon2/power1_input", "11752000\n"),
                ("sys/class/thermal/thermal_zone0/type", "acpitz\n"),
                ("sys/class/thermal/thermal_zone0/temp", "41000\n"),
            ],
        );
        let v = collect(&fs, 1);
        let by = |id: &str| v.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id}: {:?}", v.iter().map(|m| &m.id).collect::<Vec<_>>())).clone();
        assert_eq!(by("temp.coretemp.package_id_0").value, Some(52.0));
        assert_eq!(by("temp.coretemp.core_0").value, Some(48.0));
        assert_eq!(by("fan.asus.cpu_fan").value, Some(2400.0));
        assert_eq!(by("fan.asus.cpu_fan").unit, Unit::Rpm);
        assert_eq!(by("power.bat0.power1").value, Some(11.752));
        assert_eq!(by("thermal.acpitz").value, Some(41.0));
        assert_eq!(cpu_package(&v).unwrap().value, Some(52.0), "named by the driver's own label");
    }

    #[test]
    fn a_pin_with_no_sensor_behind_it_is_not_a_reading_and_two_zones_of_one_name_both_stay() {
        let fs = tree(
            "sens2",
            &[
                ("sys/class/hwmon/hwmon1/name", "spd5118\n"),
                ("sys/class/hwmon/hwmon1/temp1_input", "0\n"),
                ("sys/class/hwmon/hwmon2/name", "spd5118\n"),
                ("sys/class/hwmon/hwmon2/temp1_input", "36500\n"),
                ("sys/class/hwmon/hwmon3/name", "spd5118\n"),
                ("sys/class/hwmon/hwmon3/temp1_input", "37000\n"),
            ],
        );
        let v = collect(&fs, 1);
        assert_eq!(v.len(), 2, "the 0 °C pin is dropped: {:?}", v.iter().map(|m| (&m.id, m.value)).collect::<Vec<_>>());
        assert_ne!(v[0].id, v[1].id, "same chip name twice: distinct ids");
    }

    #[test]
    fn a_machine_with_no_sensors_says_so_once_and_no_cpu_temperature_is_guessed() {
        let fs = tree("sens3", &[("sys/class/thermal/thermal_zone0/type", "x86_pkg_temp\n"), ("sys/class/thermal/thermal_zone0/temp", "60000\n")]);
        let v = collect(&fs, 1);
        assert!(cpu_package(&v).is_none(), "a thermal zone called x86_pkg_temp is not claimed as the package temperature by this function");
        let none = collect(&tree("sens4", &[]), 1);
        assert_eq!(none.len(), 1);
        assert!(!none[0].is_ok() && none[0].value.is_none());
    }
}
