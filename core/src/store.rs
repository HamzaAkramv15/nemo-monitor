//! The history: one SQLite file (WAL) with the readings of the machine over time, the events that happened on it (crashes, failed units, the desktop's
//! findings appearing and clearing), and the desktop's findings as episodes. Raw readings are thinned with age (one minute → five minutes after two
//! days → one hour after thirty), the retention is a setting, a corrupt file is moved aside and a new one started (never a crash), and an export gives CSV.
//! Local only: it holds process names and times of a person's machine; nothing here sends anything anywhere.

use crate::metric::Metric;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

const SCHEMA: i64 = 1;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub at_ms: i64,
    /// crash | oom | unit | boot | throttle | power | finding | cleared | shell | restore | note
    pub kind: String,
    /// info | warning | error
    pub severity: String,
    pub title: String,
    pub detail: String,
    /// where it came from (journal, coredump, health, …)
    pub source: String,
    /// makes the same event from the same source not appear twice
    pub key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub at_ms: i64,
    pub avg: f64,
    pub min: f64,
    pub max: f64,
}

pub struct Store {
    db: Connection,
    pub path: PathBuf,
}

pub fn default_path() -> PathBuf {
    nemo_px::paths::home().join(".local/share/nemo-monitor/history.db")
}

fn create(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT);
         CREATE TABLE IF NOT EXISTS metrics(id TEXT NOT NULL, at_ms INTEGER NOT NULL, v REAL NOT NULL);
         CREATE INDEX IF NOT EXISTS metrics_id_at ON metrics(id, at_ms);
         CREATE TABLE IF NOT EXISTS metrics_5m(id TEXT NOT NULL, at_ms INTEGER NOT NULL, avg REAL, min REAL, max REAL, n INTEGER, PRIMARY KEY(id, at_ms));
         CREATE TABLE IF NOT EXISTS metrics_1h(id TEXT NOT NULL, at_ms INTEGER NOT NULL, avg REAL, min REAL, max REAL, n INTEGER, PRIMARY KEY(id, at_ms));
         CREATE TABLE IF NOT EXISTS events(at_ms INTEGER NOT NULL, kind TEXT NOT NULL, severity TEXT NOT NULL, title TEXT NOT NULL, detail TEXT NOT NULL, source TEXT NOT NULL, key TEXT NOT NULL, UNIQUE(source, key, kind));
         CREATE INDEX IF NOT EXISTS events_at ON events(at_ms);
         CREATE TABLE IF NOT EXISTS findings(id TEXT NOT NULL, first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL, severity TEXT, what TEXT, why TEXT, fix TEXT, active INTEGER NOT NULL, PRIMARY KEY(id, first_ms));",
    )?;
    db.execute("INSERT OR IGNORE INTO meta(k,v) VALUES('schema', ?1)", params![SCHEMA.to_string()])?;
    Ok(db)
}

fn healthy(db: &Connection) -> bool {
    db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)).map(|s| s == "ok").unwrap_or(false)
}

impl Store {
    /// open the file; one that is damaged (or not a database at all) is moved to `<name>.corrupt-<time>` and a new one is started: the history is lost, the app is not.
    /// The second value says so, to be shown (and recorded as an event).
    pub fn open(path: &Path, now_ms: i64) -> (Store, Option<PathBuf>) {
        let attempt = create(path).ok().filter(healthy);
        if let Some(db) = attempt {
            return (Store { db, path: path.to_path_buf() }, None);
        }
        let aside = path.with_extension(format!("db.corrupt-{}", now_ms / 1000));
        let _ = std::fs::rename(path, &aside);
        for ext in ["db-wal", "db-shm"] {
            let _ = std::fs::remove_file(path.with_extension(ext));
        }
        let db = create(path).or_else(|_| Connection::open_in_memory().and_then(|m| {
            m.execute_batch("CREATE TABLE metrics(id TEXT, at_ms INTEGER, v REAL); CREATE TABLE metrics_5m(id TEXT, at_ms INTEGER, avg REAL, min REAL, max REAL, n INTEGER, PRIMARY KEY(id, at_ms)); CREATE TABLE metrics_1h(id TEXT, at_ms INTEGER, avg REAL, min REAL, max REAL, n INTEGER, PRIMARY KEY(id, at_ms)); CREATE TABLE events(at_ms INTEGER, kind TEXT, severity TEXT, title TEXT, detail TEXT, source TEXT, key TEXT, UNIQUE(source,key,kind)); CREATE TABLE findings(id TEXT, first_ms INTEGER, last_ms INTEGER, severity TEXT, what TEXT, why TEXT, fix TEXT, active INTEGER, PRIMARY KEY(id, first_ms)); CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT);")?;
            Ok(m)
        })).expect("an in-memory database");
        let s = Store { db, path: path.to_path_buf() };
        let _ = s.add_event(&Event { at_ms: now_ms, kind: "note".into(), severity: "warning".into(), title: "The history file was damaged and was replaced".into(), detail: format!("the old file was kept as {}", aside.display()), source: "monitor".into(), key: format!("corrupt-{now_ms}") });
        (s, Some(aside))
    }

    pub fn in_memory() -> Store {
        let db = Connection::open_in_memory().expect("memory");
        db.execute_batch("CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT); CREATE TABLE metrics(id TEXT NOT NULL, at_ms INTEGER NOT NULL, v REAL NOT NULL); CREATE INDEX metrics_id_at ON metrics(id, at_ms); CREATE TABLE metrics_5m(id TEXT NOT NULL, at_ms INTEGER NOT NULL, avg REAL, min REAL, max REAL, n INTEGER, PRIMARY KEY(id, at_ms)); CREATE TABLE metrics_1h(id TEXT NOT NULL, at_ms INTEGER NOT NULL, avg REAL, min REAL, max REAL, n INTEGER, PRIMARY KEY(id, at_ms)); CREATE TABLE events(at_ms INTEGER NOT NULL, kind TEXT NOT NULL, severity TEXT NOT NULL, title TEXT NOT NULL, detail TEXT NOT NULL, source TEXT NOT NULL, key TEXT NOT NULL, UNIQUE(source, key, kind)); CREATE TABLE findings(id TEXT NOT NULL, first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL, severity TEXT, what TEXT, why TEXT, fix TEXT, active INTEGER NOT NULL, PRIMARY KEY(id, first_ms));").expect("schema");
        Store { db, path: PathBuf::new() }
    }

    /// the numeric readings that are ok (a reading with no value is not stored as a zero)
    pub fn append(&mut self, ms: &[Metric]) -> rusqlite::Result<usize> {
        let tx = self.db.transaction()?;
        let mut n = 0;
        {
            let mut st = tx.prepare_cached("INSERT INTO metrics(id, at_ms, v) VALUES(?1, ?2, ?3)")?;
            for m in ms.iter().filter(|m| m.is_ok()) {
                if let Some(v) = m.value.filter(|v| v.is_finite()) {
                    st.execute(params![m.id, m.at_ms as i64, v])?;
                    n += 1;
                }
            }
        }
        tx.commit()?;
        Ok(n)
    }

    /// the readings of one metric between two times, thinned to at most `max_points` by averaging in equal slices; the finest tier that covers the span is used
    pub fn series(&self, id: &str, from_ms: i64, to_ms: i64, max_points: usize) -> rusqlite::Result<Vec<Point>> {
        let mut raw: Vec<Point> = {
            let mut st = self.db.prepare_cached("SELECT at_ms, v FROM metrics WHERE id=?1 AND at_ms>=?2 AND at_ms<=?3 ORDER BY at_ms")?;
            let rows = st.query_map(params![id, from_ms, to_ms], |r| Ok(Point { at_ms: r.get(0)?, avg: r.get(1)?, min: r.get(1)?, max: r.get(1)? }))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for tier in ["metrics_5m", "metrics_1h"] {
            let mut st = self.db.prepare_cached(&format!("SELECT at_ms, avg, min, max FROM {tier} WHERE id=?1 AND at_ms>=?2 AND at_ms<=?3 ORDER BY at_ms"))?;
            let rows = st.query_map(params![id, from_ms, to_ms], |r| Ok(Point { at_ms: r.get(0)?, avg: r.get(1)?, min: r.get(2)?, max: r.get(3)? }))?;
            raw.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        raw.sort_by_key(|p| p.at_ms);
        Ok(thin(raw, max_points))
    }

    pub fn latest(&self, id: &str) -> rusqlite::Result<Option<(i64, f64)>> {
        self.db.query_row("SELECT at_ms, v FROM metrics WHERE id=?1 ORDER BY at_ms DESC LIMIT 1", params![id], |r| Ok((r.get(0)?, r.get(1)?))).optional()
    }

    pub fn ids(&self) -> rusqlite::Result<Vec<String>> {
        let mut st = self.db.prepare("SELECT DISTINCT id FROM (SELECT id FROM metrics UNION SELECT id FROM metrics_5m UNION SELECT id FROM metrics_1h) ORDER BY id")?;
        let r = st.query_map([], |r| r.get(0))?.collect();
        r
    }

    /// false when the same event (source, key, kind) is already there
    pub fn add_event(&self, e: &Event) -> rusqlite::Result<bool> {
        Ok(self.db.execute("INSERT OR IGNORE INTO events(at_ms, kind, severity, title, detail, source, key) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![e.at_ms, e.kind, e.severity, e.title, e.detail, e.source, e.key])? > 0)
    }

    pub fn events(&self, from_ms: i64, to_ms: i64) -> rusqlite::Result<Vec<Event>> {
        let mut st = self.db.prepare_cached("SELECT at_ms, kind, severity, title, detail, source, key FROM events WHERE at_ms>=?1 AND at_ms<=?2 ORDER BY at_ms")?;
        let r = st.query_map(params![from_ms, to_ms], |r| Ok(Event { at_ms: r.get(0)?, kind: r.get(1)?, severity: r.get(2)?, title: r.get(3)?, detail: r.get(4)?, source: r.get(5)?, key: r.get(6)? }))?.collect();
        r
    }

    /// the desktop's findings as episodes: one that appears is opened (and an event written), one that is gone is closed (and an event written); one that stays is touched.
    /// `now` findings: (id, severity, what, why, fix).
    pub fn record_findings(&mut self, now_ms: i64, now: &[(String, String, String, String, String)]) -> rusqlite::Result<()> {
        let open: Vec<(String, i64)> = {
            let mut st = self.db.prepare("SELECT id, first_ms FROM findings WHERE active=1")?;
            let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            r
        };
        for (id, sev, what, why, fix) in now {
            if let Some((_, first)) = open.iter().find(|(o, _)| o == id) {
                self.db.execute("UPDATE findings SET last_ms=?1, severity=?2, what=?3, why=?4, fix=?5 WHERE id=?6 AND first_ms=?7", params![now_ms, sev, what, why, fix, id, first])?;
            } else {
                self.db.execute("INSERT INTO findings(id, first_ms, last_ms, severity, what, why, fix, active) VALUES(?1,?2,?2,?3,?4,?5,?6,1)", params![id, now_ms, sev, what, why, fix])?;
                self.add_event(&Event { at_ms: now_ms, kind: "finding".into(), severity: sev.clone(), title: what.clone(), detail: why.clone(), source: "health".into(), key: format!("{id}-{now_ms}") })?;
            }
        }
        for (id, first) in open.iter().filter(|(o, _)| !now.iter().any(|n| &n.0 == o)) {
            self.db.execute("UPDATE findings SET active=0 WHERE id=?1 AND first_ms=?2", params![id, first])?;
            let what: String = self.db.query_row("SELECT what FROM findings WHERE id=?1 AND first_ms=?2", params![id, first], |r| r.get(0)).unwrap_or_default();
            self.add_event(&Event { at_ms: now_ms, kind: "cleared".into(), severity: "info".into(), title: format!("Cleared: {what}"), detail: String::new(), source: "health".into(), key: format!("{id}-{first}-cleared") })?;
        }
        Ok(())
    }

    /// how long a finding has been there: milliseconds since it first appeared (None when it is not open)
    pub fn finding_age(&self, id: &str, now_ms: i64) -> Option<i64> {
        self.db.query_row("SELECT first_ms FROM findings WHERE id=?1 AND active=1", params![id], |r| r.get::<_, i64>(0)).optional().ok().flatten().map(|f| now_ms - f)
    }

    /// thin with age: raw older than two days into five-minute buckets, those older than thirty days into one-hour buckets; and drop everything older than `keep_days`
    pub fn tidy(&mut self, now_ms: i64, keep_days: i64) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        let raw_cut = now_ms - 2 * DAY_MS;
        tx.execute("INSERT OR REPLACE INTO metrics_5m(id, at_ms, avg, min, max, n) SELECT id, (at_ms/300000)*300000, AVG(v), MIN(v), MAX(v), COUNT(*) FROM metrics WHERE at_ms<?1 GROUP BY id, (at_ms/300000)*300000", params![raw_cut])?;
        tx.execute("DELETE FROM metrics WHERE at_ms<?1", params![raw_cut])?;
        let m5_cut = now_ms - 30 * DAY_MS;
        tx.execute("INSERT OR REPLACE INTO metrics_1h(id, at_ms, avg, min, max, n) SELECT id, (at_ms/3600000)*3600000, SUM(avg*n)/SUM(n), MIN(min), MAX(max), SUM(n) FROM metrics_5m WHERE at_ms<?1 GROUP BY id, (at_ms/3600000)*3600000", params![m5_cut])?;
        tx.execute("DELETE FROM metrics_5m WHERE at_ms<?1", params![m5_cut])?;
        let keep = now_ms - keep_days.max(1) * DAY_MS;
        tx.execute("DELETE FROM metrics_1h WHERE at_ms<?1", params![keep])?;
        tx.execute("DELETE FROM events WHERE at_ms<?1", params![keep])?;
        tx.execute("DELETE FROM findings WHERE active=0 AND last_ms<?1", params![keep])?;
        tx.commit()?;
        Ok(())
    }

    /// the history of metrics matching `prefix`, as CSV (time, id, value); times in ISO-ish UTC seconds
    pub fn export_csv(&self, prefix: &str, from_ms: i64, to_ms: i64) -> rusqlite::Result<String> {
        let mut out = String::from("time_ms,id,value\n");
        let mut st = self.db.prepare("SELECT at_ms, id, v FROM metrics WHERE id LIKE ?1 AND at_ms>=?2 AND at_ms<=?3 ORDER BY at_ms, id")?;
        let rows = st.query_map(params![format!("{prefix}%"), from_ms, to_ms], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?)))?;
        for r in rows {
            let (t, id, v) = r?;
            out.push_str(&format!("{t},{id},{v}\n"));
        }
        Ok(out)
    }

    /// "forget everything": the privacy button
    pub fn forget(&mut self) -> rusqlite::Result<()> {
        self.db.execute_batch("DELETE FROM metrics; DELETE FROM metrics_5m; DELETE FROM metrics_1h; DELETE FROM events; DELETE FROM findings; VACUUM;")
    }

    pub fn count(&self) -> (i64, i64) {
        let c = |t: &str| self.db.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        (c("metrics") + c("metrics_5m") + c("metrics_1h"), c("events"))
    }
}

/// at most `n` points: equal slices of time, each the average (with the min and max kept), so a spike is still in the picture
pub fn thin(v: Vec<Point>, n: usize) -> Vec<Point> {
    if n == 0 || v.len() <= n {
        return v;
    }
    let (t0, t1) = (v[0].at_ms, v[v.len() - 1].at_ms);
    let span = ((t1 - t0) as f64 / n as f64).max(1.0);
    let mut out: Vec<(usize, Vec<&Point>)> = vec![];
    for p in &v {
        let b = (((p.at_ms - t0) as f64 / span) as usize).min(n - 1);
        match out.last_mut() {
            Some((lb, g)) if *lb == b => g.push(p),
            _ => out.push((b, vec![p])),
        }
    }
    out.into_iter().map(|(_, g)| Point { at_ms: g[g.len() / 2].at_ms, avg: g.iter().map(|p| p.avg).sum::<f64>() / g.len() as f64, min: g.iter().map(|p| p.min).fold(f64::MAX, f64::min), max: g.iter().map(|p| p.max).fold(f64::MIN, f64::max) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metric::Unit;

    fn m(id: &str, at: u64, v: f64) -> Metric {
        Metric::ok(id, id, v, Unit::Count, "test", at)
    }
    fn ev(at: i64, key: &str) -> Event {
        Event { at_ms: at, kind: "crash".into(), severity: "error".into(), title: "x crashed".into(), detail: "d".into(), source: "coredump".into(), key: key.into() }
    }

    #[test]
    fn readings_go_in_and_come_out_as_a_series_and_a_gone_reading_is_not_stored_as_zero() {
        let mut s = Store::in_memory();
        let gone = Metric::gone("temp.x", "x", Unit::Celsius, "hwmon", "no sensor", 1000);
        let n = s.append(&[m("cpu.load1", 1000, 1.5), m("cpu.load1", 2000, 2.5), gone, Metric::word("g", "g", "powersave", "s", 1000)]).unwrap();
        assert_eq!(n, 2, "a missing reading and a word are not numbers to store");
        let v = s.series("cpu.load1", 0, 10_000, 100).unwrap();
        assert_eq!(v.iter().map(|p| p.avg).collect::<Vec<_>>(), [1.5, 2.5]);
        assert!(s.series("temp.x", 0, 10_000, 100).unwrap().is_empty());
        assert_eq!(s.latest("cpu.load1").unwrap(), Some((2000, 2.5)));
        assert_eq!(s.ids().unwrap(), ["cpu.load1"]);
    }

    #[test]
    fn thinning_keeps_a_spike_in_the_picture() {
        let pts: Vec<Point> = (0..1000).map(|i| { let v = if i == 500 { 100.0 } else { 1.0 }; Point { at_ms: i * 1000, avg: v, min: v, max: v } }).collect();
        let t = thin(pts, 50);
        assert!(t.len() <= 50);
        assert_eq!(t.iter().map(|p| p.max as i64).max(), Some(100), "the max of a slice survives the averaging");
        assert!(t.iter().all(|p| p.avg < 100.0), "the average of the slice is smoothed");
        assert_eq!(thin(vec![], 10).len(), 0);
        assert_eq!(thin((0..5).map(|i| Point { at_ms: i, avg: 1.0, min: 1.0, max: 1.0 }).collect(), 10).len(), 5, "fewer than the limit: untouched");
    }

    #[test]
    fn the_same_event_twice_is_one_event() {
        let s = Store::in_memory();
        assert!(s.add_event(&ev(10, "pid-1")).unwrap());
        assert!(!s.add_event(&ev(20, "pid-1")).unwrap(), "same source, key and kind");
        assert!(s.add_event(&ev(30, "pid-2")).unwrap());
        assert_eq!(s.events(0, 100).unwrap().len(), 2);
        assert_eq!(s.events(25, 100).unwrap().len(), 1);
    }

    #[test]
    fn findings_open_stay_and_clear_as_episodes_with_events() {
        let mut s = Store::in_memory();
        let disk = ("disk".to_string(), "warning".to_string(), "The disk is getting full".to_string(), "8 % free".to_string(), "free space".to_string());
        s.record_findings(1000, &[disk.clone()]).unwrap();
        s.record_findings(2000, &[disk.clone()]).unwrap();
        assert_eq!(s.events(0, 10_000).unwrap().iter().filter(|e| e.kind == "finding").count(), 1, "it appeared once, however many times it was seen");
        assert_eq!(s.finding_age("disk", 5000), Some(4000), "how long it has been there");
        s.record_findings(3000, &[]).unwrap();
        let e = s.events(0, 10_000).unwrap();
        assert!(e.iter().any(|x| x.kind == "cleared" && x.title.contains("The disk is getting full")));
        assert_eq!(s.finding_age("disk", 5000), None, "closed");
        // it comes back: a new episode
        s.record_findings(4000, &[disk]).unwrap();
        assert_eq!(s.events(0, 10_000).unwrap().iter().filter(|e| e.kind == "finding").count(), 2);
    }

    #[test]
    fn data_is_thinned_with_age_and_nothing_is_lost_in_the_averages() {
        let mut s = Store::in_memory();
        let day = DAY_MS as u64;
        let now = 100 * day;
        // 12 raw readings of one 5-minute bucket, 3 days ago: value 10 (x6) and 20 (x6); and one reading from now
        let base = now - 3 * day;
        let mut v: Vec<Metric> = (0..12).map(|i| m("a", base + i * 20_000, if i < 6 { 10.0 } else { 20.0 })).collect();
        v.push(m("a", now - 1000, 99.0));
        s.append(&v).unwrap();
        s.tidy(now as i64, 365).unwrap();
        let (raw_and_tiers, _) = s.count();
        assert_eq!(raw_and_tiers, 2, "the 12 old readings became one bucket; the new one stays raw");
        let old = s.series("a", 0, (now - 2 * day) as i64, 100).unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!((old[0].avg, old[0].min, old[0].max), (15.0, 10.0, 20.0), "the average, the min and the max of the bucket");
        // 40 days later the five-minute bucket becomes an hour bucket, weighted by its count
        s.tidy((now + 40 * day) as i64, 365).unwrap();
        let h = s.series("a", 0, (now - 2 * day) as i64, 100).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].avg, 15.0);
    }

    #[test]
    fn retention_drops_what_is_older_than_the_setting() {
        let mut s = Store::in_memory();
        let day = DAY_MS as u64;
        let now = 400 * day;
        s.append(&[m("a", now - 200 * day, 1.0), m("a", now - 10 * day, 2.0)]).unwrap();
        s.add_event(&ev((now - 200 * day) as i64, "old")).unwrap();
        s.tidy(now as i64, 30).unwrap();
        assert!(s.series("a", 0, now as i64, 100).unwrap().iter().all(|p| p.avg != 1.0), "the 200-day-old reading is gone with a 30-day retention");
        assert!(s.events(0, now as i64).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_file_is_moved_aside_and_a_new_history_started_with_a_note() {
        let d = std::env::temp_dir().join(format!("nemo-mon-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("history.db");
        std::fs::write(&p, b"this is not a sqlite file at all, just text that a crash left behind").unwrap();
        let (mut s, aside) = Store::open(&p, 5_000_000);
        let aside = aside.expect("it must say that it started over");
        assert!(aside.exists(), "the damaged file is kept");
        s.append(&[m("a", 1000, 1.0)]).unwrap();
        assert_eq!(s.count().0, 1, "the new history works");
        assert!(s.events(0, i64::MAX).unwrap().iter().any(|e| e.title.contains("damaged")), "and the loss is on the record");
        // a good file reopens with its content and no complaint
        drop(s);
        let (s2, none) = Store::open(&p, 6_000_000);
        assert!(none.is_none());
        assert_eq!(s2.count().0, 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn export_and_forget() {
        let mut s = Store::in_memory();
        s.append(&[m("cpu.load1", 1000, 1.5), m("mem.used_pct", 1000, 40.0)]).unwrap();
        let csv = s.export_csv("cpu.", 0, 5000).unwrap();
        assert_eq!(csv, "time_ms,id,value\n1000,cpu.load1,1.5\n");
        s.add_event(&ev(1, "k")).unwrap();
        s.forget().unwrap();
        assert_eq!(s.count(), (0, 0));
    }
}
