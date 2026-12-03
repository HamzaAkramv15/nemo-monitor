//! Which programs use the graphics chip, from the kernel's per-open-file statistics (`/proc/PID/fdinfo/N`, the `drm-*` keys that i915, xe, amdgpu and a few other
//! drivers print). Reading these files only asks the kernel for counters it already keeps: it does not touch the chip, so it cannot wake one that is asleep.
//!
//! What is reliable: only drivers that print `drm-engine-*` (busy time in ns) and `drm-*` memory lines. The NVIDIA proprietary driver prints none of them, so a
//! machine on it simply has no per-program numbers (the page says so). One program may hold several files of the same graphics client (a duplicated descriptor):
//! they are counted once, by (driver, client id).

use std::collections::{HashMap, HashSet};

use crate::metric::Fs;

/// one graphics client of one program: busy time per engine (ns, since the client was created) and memory per region (bytes)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Client {
    pub pid: u32,
    pub driver: String,
    pub client_id: String,
    pub engines: HashMap<String, u64>,
    pub memory: HashMap<String, u64>,
}

/// `12 KiB`, `80 MiB`, `0`, `5 B` → bytes
fn bytes_of(v: &str) -> Option<u64> {
    let mut it = v.split_whitespace();
    let n: u64 = it.next()?.parse().ok()?;
    Some(match it.next() {
        None | Some("B") => n,
        Some("KiB") => n * 1024,
        Some("MiB") => n * 1024 * 1024,
        Some("GiB") => n * 1024 * 1024 * 1024,
        _ => return None,
    })
}

/// the text of one fdinfo file → the client it describes (None: not a graphics file, or one without a client id)
pub fn parse_fdinfo(pid: u32, text: &str) -> Option<Client> {
    let mut c = Client { pid, ..Default::default() };
    for l in text.lines() {
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        match k {
            "drm-driver" => c.driver = v.to_string(),
            "drm-client-id" => c.client_id = v.to_string(),
            _ => {
                if let Some(e) = k.strip_prefix("drm-engine-") {
                    // `drm-engine-capacity-*` is a count, not a time
                    if !e.starts_with("capacity-") {
                        if let Some(ns) = v.strip_suffix("ns").map(|x| x.trim()).and_then(|x| x.parse::<u64>().ok()) {
                            c.engines.insert(e.to_string(), ns);
                        }
                    }
                } else if let Some(r) = k.strip_prefix("drm-resident-").or_else(|| k.strip_prefix("drm-memory-")) {
                    if let Some(b) = bytes_of(v) {
                        c.memory.insert(r.to_string(), b);
                    }
                }
            }
        }
    }
    if c.driver.is_empty() || c.client_id.is_empty() {
        return None;
    }
    Some(c)
}

/// every graphics client of every program, once each. Programs whose files cannot be read (other users') are skipped, not guessed.
pub fn sample(fs: &Fs) -> Vec<Client> {
    let mut out = vec![];
    for pid in fs.list("proc").into_iter().filter_map(|n| n.parse::<u32>().ok()) {
        let mut seen: HashSet<(String, String)> = HashSet::new();
        for fd in fs.list(&format!("proc/{pid}/fdinfo")) {
            let Ok(t) = fs.read(&format!("proc/{pid}/fdinfo/{fd}")) else { continue };
            if !t.contains("drm-driver") {
                continue;
            }
            if let Some(c) = parse_fdinfo(pid, &t) {
                if seen.insert((c.driver.clone(), c.client_id.clone())) {
                    out.push(c);
                }
            }
        }
    }
    out
}

/// what one program does with the graphics chip over the time between two samples
#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub pid: u32,
    pub driver: String,
    /// the busiest engine's share of the time, 0 to 100 (more than one engine can be busy at once; the largest is shown)
    pub busy_pct: f32,
    /// which engine that is (`render`, `gfx`, `video`…)
    pub engine: String,
    /// memory held in total
    pub memory: u64,
}

/// busy share between two samples `dt_ns` apart; a client new in `cur` has no earlier reading and shows 0 busy (its memory is still shown)
pub fn usage(prev: &[Client], cur: &[Client], dt_ns: u64) -> Vec<Use> {
    let before: HashMap<(u32, &str, &str), &Client> = prev.iter().map(|c| ((c.pid, c.driver.as_str(), c.client_id.as_str()), c)).collect();
    // one row per program: its clients added up
    let mut per: HashMap<u32, Use> = HashMap::new();
    for c in cur {
        let mut best = (0.0f32, String::new());
        if let Some(p) = before.get(&(c.pid, c.driver.as_str(), c.client_id.as_str())) {
            for (e, ns) in &c.engines {
                let d = ns.saturating_sub(p.engines.get(e).copied().unwrap_or(*ns));
                let pct = if dt_ns == 0 { 0.0 } else { (d as f64 / dt_ns as f64 * 100.0).min(100.0) as f32 };
                if pct > best.0 {
                    best = (pct, e.clone());
                }
            }
        }
        let mem: u64 = c.memory.values().sum();
        let u = per.entry(c.pid).or_insert(Use { pid: c.pid, driver: c.driver.clone(), busy_pct: 0.0, engine: String::new(), memory: 0 });
        u.memory += mem;
        if best.0 > u.busy_pct {
            u.busy_pct = best.0;
            u.engine = best.1;
        }
    }
    let mut v: Vec<Use> = per.into_values().collect();
    v.sort_by(|a, b| b.busy_pct.total_cmp(&a.busy_pct).then(b.memory.cmp(&a.memory)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    const I915: &str = "pos:\t0\nflags:\t02104002\ndrm-driver:\ti915\ndrm-client-id:\t7\ndrm-pdev:\t0000:00:02.0\ndrm-total-system0:\t229540 KiB\ndrm-shared-system0:\t80 MiB\ndrm-resident-system0:\t163352 KiB\ndrm-engine-render:\t1446431380264 ns\ndrm-engine-copy:\t0 ns\ndrm-engine-video:\t0 ns\n";
    const AMD: &str = "drm-driver:\tamdgpu\ndrm-client-id:\t12\ndrm-engine-gfx:\t5000000000 ns\ndrm-engine-capacity-gfx:\t1\ndrm-memory-vram:\t2048 KiB\ndrm-memory-gtt:\t1 MiB\n";

    #[test]
    fn intel_and_amd_files_are_read_and_others_are_not_graphics() {
        let c = parse_fdinfo(10, I915).unwrap();
        assert_eq!((c.driver.as_str(), c.client_id.as_str()), ("i915", "7"));
        assert_eq!(c.engines["render"], 1_446_431_380_264);
        assert_eq!(c.memory["system0"], 163352 * 1024, "resident memory, not the shared or total lines");
        let a = parse_fdinfo(11, AMD).unwrap();
        assert!(!a.engines.contains_key("capacity-gfx"), "an engine count is not a time");
        assert_eq!(a.memory.values().sum::<u64>(), 2048 * 1024 + 1024 * 1024);
        assert!(parse_fdinfo(1, "pos:\t0\nflags:\t0100002\n").is_none(), "an ordinary file");
        assert!(parse_fdinfo(1, "drm-driver:\tnvidia\n").is_none(), "no client id, nothing to count");
        assert!(parse_fdinfo(1, "drm-driver:\ti915\ndrm-client-id:\t1\ndrm-engine-render:\tgarbage ns\n").unwrap().engines.is_empty(), "a broken number is dropped, not guessed");
    }

    #[test]
    fn a_duplicated_descriptor_is_one_client_and_unreadable_programs_are_skipped() {
        let fs = tree("gpufd", &[("proc/10/fdinfo/3", I915), ("proc/10/fdinfo/9", I915), ("proc/10/fdinfo/4", "pos:\t0\n"), ("proc/11/fdinfo/5", AMD), ("proc/abc/fdinfo/1", I915)]);
        let s = sample(&fs);
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(s.iter().any(|c| c.pid == 10) && s.iter().any(|c| c.pid == 11));
    }

    #[test]
    fn usage_is_the_busy_share_between_two_samples_and_a_new_client_starts_at_zero() {
        let mut a = parse_fdinfo(10, I915).unwrap();
        let mut b = a.clone();
        b.engines.insert("render".into(), a.engines["render"] + 500_000_000);
        let newcomer = parse_fdinfo(11, AMD).unwrap();
        let u = usage(&[a.clone()], &[b.clone(), newcomer.clone()], 1_000_000_000);
        assert_eq!(u[0].pid, 10);
        assert!((u[0].busy_pct - 50.0).abs() < 0.01 && u[0].engine == "render", "{u:?}");
        assert_eq!(u[1].busy_pct, 0.0, "no earlier reading, no rate");
        assert!(u[1].memory > 0);
        // a counter that went backwards (a client that was recreated) is not a huge number
        a.engines.insert("render".into(), b.engines["render"] + 10);
        assert_eq!(usage(&[a], &[b], 1_000_000_000)[0].busy_pct, 0.0);
    }
}
