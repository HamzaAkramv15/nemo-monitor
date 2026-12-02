//! The metric model: what every reading of the machine looks like. A reading has a value *or a reason it has none*; it says where it came from, when,
//! how often it is refreshed, and whether it was measured or estimated. "Unavailable" is a state, never a zero: a screen that shows 0 for a sensor that
//! does not exist lies, and the whole monitor is built not to.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Ok,
    /// the machine does not have it (no such file, no such device), with the reason in words
    Unavailable(String),
    /// the machine has it and this person may not read it: what is needed
    Denied { why: String, fix: String },
    /// it was read, but longer ago than three of its intervals
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Measured,
    /// computed from measurements (a runtime from a discharge rate): the screen says so
    Estimated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Percent,
    Celsius,
    Rpm,
    Watt,
    WattHour,
    Megahertz,
    Bytes,
    BytesPerSec,
    PerSec,
    Millis,
    Minutes,
    Count,
    Flag,
    /// no number: the text is the reading
    Text,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Metric {
    /// stable, dotted, used as the key of the history: `cpu.freq.mhz`, `temp.coretemp.package_id_0`
    pub id: String,
    /// a name for a person
    pub label: String,
    pub value: Option<f64>,
    /// the reading when it is words (a governor, a profile)
    pub text: Option<String>,
    pub unit: Unit,
    /// the file or the tool the reading came from
    pub source: String,
    /// unix time in milliseconds
    pub at_ms: u64,
    pub interval_ms: u32,
    pub state: State,
    pub kind: Kind,
}

impl Metric {
    pub fn ok(id: impl Into<String>, label: impl Into<String>, value: f64, unit: Unit, source: impl Into<String>, at_ms: u64) -> Metric {
        Metric { id: id.into(), label: label.into(), value: Some(value), text: None, unit, source: source.into(), at_ms, interval_ms: 5000, state: State::Ok, kind: Kind::Measured }
    }
    pub fn word(id: impl Into<String>, label: impl Into<String>, text: impl Into<String>, source: impl Into<String>, at_ms: u64) -> Metric {
        Metric { id: id.into(), label: label.into(), value: None, text: Some(text.into()), unit: Unit::Text, source: source.into(), at_ms, interval_ms: 5000, state: State::Ok, kind: Kind::Measured }
    }
    pub fn gone(id: impl Into<String>, label: impl Into<String>, unit: Unit, source: impl Into<String>, why: impl Into<String>, at_ms: u64) -> Metric {
        Metric { id: id.into(), label: label.into(), value: None, text: None, unit, source: source.into(), at_ms, interval_ms: 5000, state: State::Unavailable(why.into()), kind: Kind::Measured }
    }
    pub fn denied(id: impl Into<String>, label: impl Into<String>, unit: Unit, source: impl Into<String>, why: impl Into<String>, fix: impl Into<String>, at_ms: u64) -> Metric {
        Metric { id: id.into(), label: label.into(), value: None, text: None, unit, source: source.into(), at_ms, interval_ms: 5000, state: State::Denied { why: why.into(), fix: fix.into() }, kind: Kind::Measured }
    }
    pub fn estimated(mut self) -> Metric {
        self.kind = Kind::Estimated;
        self
    }
    pub fn every(mut self, ms: u32) -> Metric {
        self.interval_ms = ms;
        self
    }
    pub fn is_ok(&self) -> bool {
        self.state == State::Ok
    }
    /// stale when it is older than three intervals
    pub fn aged(mut self, now_ms: u64) -> Metric {
        if self.state == State::Ok && now_ms.saturating_sub(self.at_ms) > 3 * self.interval_ms as u64 {
            self.state = State::Stale;
        }
        self
    }
    /// what a screen shows: the number with its unit, the words, or the reason: never a 0 for "no reading"
    pub fn shown(&self) -> String {
        match &self.state {
            State::Ok | State::Stale => match (self.value, &self.text) {
                (Some(v), _) => format!("{}{}", fmt(v, self.unit), if self.state == State::Stale { " (old)" } else { "" }),
                (None, Some(t)) => t.clone(),
                _ => "—".into(),
            },
            State::Unavailable(why) => format!("— ({why})"),
            State::Denied { why, .. } => format!("— (needs permission: {why})"),
        }
    }
}

/// a number with its unit, sensibly rounded
pub fn fmt(v: f64, u: Unit) -> String {
    match u {
        Unit::Percent => format!("{v:.0} %"),
        Unit::Celsius => format!("{v:.0} °C"),
        Unit::Rpm => format!("{v:.0} rpm"),
        Unit::Watt => format!("{v:.1} W"),
        Unit::WattHour => format!("{v:.1} Wh"),
        Unit::Megahertz => format!("{v:.0} MHz"),
        Unit::Bytes => bytes(v),
        Unit::BytesPerSec => format!("{}/s", bytes(v)),
        Unit::PerSec => format!("{v:.0}/s"),
        Unit::Millis => if v < 10.0 { format!("{v:.1} ms") } else { format!("{v:.0} ms") },
        Unit::Minutes => if v >= 90.0 { format!("{:.1} h", v / 60.0) } else { format!("{v:.0} min") },
        // whole numbers stay whole (a counter of two million), a load of 3.2 keeps its decimals
        Unit::Count => if (v - v.round()).abs() < 1e-9 || v.abs() >= 1000.0 { format!("{v:.0}") } else { format!("{v:.2}") },
        Unit::Flag => if v != 0.0 { "yes".into() } else { "no".into() },
        Unit::Text => format!("{v}"),
    }
}

pub fn bytes(v: f64) -> String {
    let (mut x, mut i) = (v.abs(), 0);
    while x >= 1024.0 && i < 4 {
        x /= 1024.0;
        i += 1;
    }
    let u = ["B", "KiB", "MiB", "GiB", "TiB"][i];
    if i == 0 { format!("{x:.0} {u}") } else if x >= 100.0 { format!("{x:.0} {u}") } else { format!("{x:.1} {u}") }
}

/// the files of a machine under a root (`/` for the real one, a folder of fixtures in tests); a failed read says why in the model's own words
#[derive(Clone, Debug)]
pub struct Fs {
    pub root: PathBuf,
}

impl Fs {
    pub fn real() -> Fs {
        Fs { root: PathBuf::from("/") }
    }
    pub fn at(root: impl Into<PathBuf>) -> Fs {
        Fs { root: root.into() }
    }
    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel.trim_start_matches('/'))
    }
    /// the text of a file, trimmed; Err is the `State` to show
    pub fn read(&self, rel: &str) -> Result<String, State> {
        match std::fs::read_to_string(self.path(rel)) {
            Ok(t) => Ok(t.trim().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Err(State::Denied { why: format!("{rel} is readable by root only"), fix: String::new() }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(State::Unavailable(format!("this machine has no {rel}"))),
            Err(e) => Err(State::Unavailable(format!("{rel}: {e}"))),
        }
    }
    pub fn num(&self, rel: &str) -> Result<f64, State> {
        let t = self.read(rel)?;
        t.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).ok_or_else(|| State::Unavailable(format!("{rel} does not hold a number")))
    }
    pub fn exists(&self, rel: &str) -> bool {
        self.path(rel).exists()
    }
    /// the names in a folder, sorted (empty when there is none)
    pub fn list(&self, rel: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.path(rel)).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
        v.sort();
        v
    }
}

/// a state turned into a metric that has no value
pub fn from_state(id: impl Into<String>, label: impl Into<String>, unit: Unit, source: &str, st: State, at_ms: u64) -> Metric {
    Metric { id: id.into(), label: label.into(), value: None, text: None, unit, source: source.into(), at_ms, interval_ms: 5000, state: st, kind: Kind::Measured }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn exists(p: &Path) -> bool {
    p.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_reading_is_a_dash_with_a_reason_never_a_zero() {
        let m = Metric::gone("temp.x", "x", Unit::Celsius, "hwmon", "no sensor", 1);
        assert_eq!(m.value, None);
        assert!(m.shown().starts_with('—') && m.shown().contains("no sensor"), "{}", m.shown());
        assert!(!m.shown().contains('0'), "never a 0");
        let d = Metric::denied("p", "power", Unit::Watt, "rapl", "energy_uj is root-only", "sudo chmod a+r …", 1);
        assert!(d.shown().contains("needs permission"));
        assert!(matches!(d.state, State::Denied { .. }));
    }

    #[test]
    fn numbers_carry_their_units_and_old_readings_say_so() {
        assert_eq!(Metric::ok("a", "a", 43.4, Unit::Celsius, "s", 1000).shown(), "43 °C");
        assert_eq!(Metric::ok("a", "a", 8.25, Unit::Watt, "s", 1000).shown(), "8.2 W");
        assert_eq!(Metric::word("g", "governor", "powersave", "cpufreq", 1).shown(), "powersave");
        let old = Metric::ok("a", "a", 5.0, Unit::Percent, "s", 1000).every(1000).aged(10_000);
        assert_eq!(old.state, State::Stale);
        assert!(old.shown().ends_with("(old)"));
        let fresh = Metric::ok("a", "a", 5.0, Unit::Percent, "s", 9000).every(1000).aged(10_000);
        assert_eq!(fresh.state, State::Ok);
        assert_eq!(Metric::ok("a", "a", 1.0, Unit::Minutes, "s", 1).estimated().kind, Kind::Estimated);
    }

    #[test]
    fn sizes_and_durations_read_naturally() {
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(1536.0), "1.5 KiB");
        assert_eq!(bytes(6.5 * 1024.0 * 1024.0 * 1024.0), "6.5 GiB");
        assert_eq!(fmt(45.0, Unit::Minutes), "45 min");
        assert_eq!(fmt(150.0, Unit::Minutes), "2.5 h");
        assert_eq!(fmt(0.34, Unit::Millis), "0.3 ms");
        assert_eq!(fmt(1.0, Unit::Flag), "yes");
        assert_eq!(fmt(3.2, Unit::Count), "3.20");
        assert_eq!(fmt(2_084_226.0, Unit::Count), "2084226");
        assert_eq!(fmt(4.0, Unit::Count), "4");
    }

    #[test]
    fn the_filesystem_view_tells_missing_from_denied_from_garbage() {
        let d = std::env::temp_dir().join(format!("nemo-mon-fs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sys")).unwrap();
        std::fs::write(d.join("sys/n"), "42\n").unwrap();
        std::fs::write(d.join("sys/bad"), "not a number\n").unwrap();
        let fs = Fs::at(&d);
        assert_eq!(fs.num("sys/n"), Ok(42.0));
        assert!(matches!(fs.num("sys/bad"), Err(State::Unavailable(m)) if m.contains("number")));
        assert!(matches!(fs.read("sys/none"), Err(State::Unavailable(m)) if m.contains("no sys/none")));
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(d.join("sys/secret"), "1").unwrap();
        std::fs::set_permissions(d.join("sys/secret"), std::fs::Permissions::from_mode(0o000)).unwrap();
        // root can read anything: the test only asserts when the file really is unreadable
        if std::fs::read_to_string(d.join("sys/secret")).is_err() {
            assert!(matches!(fs.read("sys/secret"), Err(State::Denied { .. })));
        }
        assert_eq!(fs.list("sys"), ["bad", "n", "secret"]);
        assert!(fs.list("absent").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
