//! The collectors: each one reads a part of the machine through `Fs` (so a folder of fixtures can stand in for `/proc` and `/sys`) and returns
//! metrics. Parsers are separate functions over text and are tested with the malformed, the missing and the denied. Collectors that need two
//! readings (rates) take the previous raw sample and return the new one.

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod gpufd;
pub mod hw;
pub mod memory;
pub mod net;
pub mod power;
pub mod sensors;

/// a fake machine for the tests: files written under a temporary folder, then read through `Fs` like the real ones
#[cfg(test)]
pub fn tree(tag: &str, files: &[(&str, &str)]) -> crate::metric::Fs {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("nemo-mon-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    for (p, t) in files {
        let f = d.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, t).unwrap();
    }
    std::fs::create_dir_all(&d).unwrap();
    crate::metric::Fs::at(d)
}

/// a name that is safe in a metric id: lower case, letters and digits, the rest an underscore
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut us = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            us = false;
        } else if !us && !out.is_empty() {
            out.push('_');
            us = true;
        }
    }
    out.trim_end_matches('_').to_string()
}
