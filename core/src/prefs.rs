//! The monitor's own settings: whether to keep a history on disk, for how long, and which host to ping for the network test. One small file; a missing or
//! broken one gives the defaults (recording OFF: the history holds the names of programs, so it starts only when the person says so).

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub record: bool,
    pub keep_days: i64,
    /// a host to ping for packet loss and round trip; empty: none
    pub ping_host: String,
    /// the monitoring level the person last chose: 1 beginner, 2 technical, 3 advanced (0: never chosen)
    pub level: u8,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { record: false, keep_days: 90, ping_host: String::new(), level: 0 }
    }
}

pub fn path() -> PathBuf {
    nemo_px::paths::home().join(".config/nemo-monitor/settings.json")
}

pub fn parse(text: &str) -> Prefs {
    let d = Prefs::default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return d };
    Prefs {
        record: v.get("record").and_then(|x| x.as_bool()).unwrap_or(d.record),
        keep_days: v.get("keepDays").and_then(|x| x.as_i64()).map(|n| n.clamp(1, 3650)).unwrap_or(d.keep_days),
        ping_host: v.get("pingHost").and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| s.len() <= 253 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == ':' || c == '-')).unwrap_or_default(),
        level: v.get("level").and_then(|x| x.as_u64()).filter(|n| (1..=3).contains(n)).map(|n| n as u8).unwrap_or(0),
    }
}

pub fn to_json(p: &Prefs) -> String {
    serde_json::to_string_pretty(&serde_json::json!({ "record": p.record, "keepDays": p.keep_days, "pingHost": p.ping_host, "level": p.level })).unwrap_or_default() + "\n"
}

pub fn load() -> Prefs {
    std::fs::read_to_string(path()).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(p: &Prefs) -> std::io::Result<()> {
    let f = path();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, to_json(p))?;
    std::fs::rename(tmp, f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_broken_or_odd_files_give_safe_defaults_and_recording_is_off() {
        assert_eq!(parse(""), Prefs::default());
        assert!(!Prefs::default().record, "recording starts only when the person says so");
        assert_eq!(parse("{ not json").keep_days, 90);
        let p = parse(r#"{"record":true,"keepDays":100000,"pingHost":"1.1.1.1"}"#);
        assert_eq!((p.record, p.keep_days, p.ping_host.as_str()), (true, 3650, "1.1.1.1"), "the retention is clamped");
        assert_eq!(parse(r#"{"keepDays":0}"#).keep_days, 1);
        assert_eq!(parse(r#"{"pingHost":"a b; rm -rf /"}"#).ping_host, "", "a host with odd characters is dropped, not run");
        assert_eq!(parse(r#"{"record":"yes"}"#).record, false, "a wrong type is the default");
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let p = Prefs { record: true, keep_days: 30, ping_host: "example.org".into(), level: 3 };
        assert_eq!(parse(&to_json(&p)), p);
    }
}
