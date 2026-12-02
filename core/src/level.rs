//! The three explanation levels and small formatting helpers.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Beginner,
    Intermediate,
    Advanced,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Beginner, Level::Intermediate, Level::Advanced];

    pub fn name(self) -> &'static str {
        match self {
            Level::Beginner => "Beginner",
            Level::Intermediate => "Technical",
            Level::Advanced => "Advanced",
        }
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Level::Beginner => "Plain words. Only what matters, and what to do about it.",
            Level::Intermediate => "Real metrics with units: tables, charts and proper terms.",
            Level::Advanced => "Expert console: raw counters, statistics, internals and sources.",
        }
    }

    pub fn pick<'a>(self, b: &'a str, i: &'a str, a: &'a str) -> &'a str {
        match self {
            Level::Beginner => b,
            Level::Intermediate => i,
            Level::Advanced => a,
        }
    }
}

pub fn bytes(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} B", n)
    } else if v >= 100.0 {
        format!("{:.0} {}", v, U[i])
    } else {
        format!("{:.1} {}", v, U[i])
    }
}

pub fn rate(n: u64) -> String {
    format!("{}/s", bytes(n))
}

pub fn bits_rate(n: u64) -> String {
    let bits = n as f64 * 8.0;
    if bits >= 1e9 {
        format!("{:.2} Gbit/s", bits / 1e9)
    } else if bits >= 1e6 {
        format!("{:.1} Mbit/s", bits / 1e6)
    } else if bits >= 1e3 {
        format!("{:.0} kbit/s", bits / 1e3)
    } else {
        format!("{:.0} bit/s", bits)
    }
}

pub fn duration(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{}d {}h", d, h)
    } else if h > 0 {
        format!("{}h {}m", h, m)
    } else if m > 0 {
        format!("{}m {}s", m, secs % 60)
    } else {
        format!("{}s", secs)
    }
}

pub fn duration_words(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    if d >= 2 {
        format!("{} days", d)
    } else if d == 1 {
        format!("1 day {} hours", h)
    } else if h >= 1 {
        format!("{} hours", h)
    } else {
        format!("{} minutes", (secs / 60).max(1))
    }
}

/// Friendly size for beginners: "about 2 GB".
pub fn bytes_words(n: u64) -> String {
    let gb = n as f64 / 1_073_741_824.0;
    if gb >= 10.0 {
        format!("about {:.0} GB", gb)
    } else if gb >= 1.0 {
        format!("about {:.1} GB", gb)
    } else {
        format!("about {:.0} MB", n as f64 / 1_048_576.0)
    }
}

/// Port number to the service people know it by.
pub fn port_name(port: &str) -> Option<&'static str> {
    Some(match port {
        "443" => "secure web (HTTPS)",
        "80" => "web (HTTP, not encrypted)",
        "53" => "DNS (looking up website names)",
        "22" => "SSH (remote login)",
        "25" | "465" | "587" => "email sending (SMTP)",
        "993" | "143" => "email reading (IMAP)",
        "5223" => "Push notifications (XMPP over TLS)",
        "5228" => "Google push notifications",
        "123" => "time sync (NTP)",
        "3478" | "19302" => "video calls (STUN)",
        "5353" => "local device discovery (Bonjour)",
        "8080" | "8443" => "alternative web",
        "5000" | "7000" => "AirPlay / local service",
        "631" => "printing (IPP)",
        "445" | "139" => "file sharing (SMB)",
        _ => return None,
    })
}
