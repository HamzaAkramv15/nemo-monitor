//! Process classification: is this an application, part of the system, a background service, an app's helper, something typed in a terminal, or unknown?
//! The question is answered from evidence, strongest first, and the answer says how sure it is:
//!
//! 1. the kernel (a kernel thread has no executable);
//! 2. the systemd control group the process lives in: `app-*.scope` means the desktop launched it as an application, `system.slice/x.service` a system service,
//!    `session.slice` a part of the login session, `session-N.scope` something started from a login shell;
//! 3. the knowledge base (a known program by name);
//! 4. where the executable lives (a Flatpak, a Snap, an AppImage, your own install, the system's folders), which alone only *suggests* a class.
//!
//! An executable in /usr/bin is not an application by that fact, and an installed application is not a background service by that fact: the path is only used when
//! nothing stronger is known, and then the answer is marked as inferred. Where nothing is known the answer is Unknown, never a guess dressed as certainty.

use crate::data::ProcInfo;
use crate::knowledge::{self, Kind};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    /// the system itself says so (control group, kernel thread, a known program)
    Confirmed,
    /// concluded from the path or the name: probably right
    Inferred,
    /// nothing reliable is known
    Unknown,
}

impl Confidence {
    pub fn label(self) -> &'static str {
        match self {
            Confidence::Confirmed => "confirmed",
            Confidence::Inferred => "inferred",
            Confidence::Unknown => "not known",
        }
    }
}

/// where a program came from, as far as its path and group say
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Kernel,
    /// installed by the system's package manager (the package itself is looked up on demand)
    Package,
    Flatpak,
    Snap,
    AppImage,
    /// installed by hand or by a developer tool: /opt, /usr/local, the home folder
    Manual,
    Unknown,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Origin::Kernel => "the kernel",
            Origin::Package => "installed with the system's package manager",
            Origin::Flatpak => "a Flatpak",
            Origin::Snap => "a Snap",
            Origin::AppImage => "an AppImage",
            Origin::Manual => "installed by hand",
            Origin::Unknown => "unknown origin",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    pub kind: Kind,
    pub confidence: Confidence,
    pub origin: Origin,
    /// the systemd unit it belongs to, when it has one
    pub unit: Option<String>,
    /// why this class, in words a person can read (English labels, translated when shown)
    pub evidence: Vec<String>,
}

// ------------------------------------------------------------------ control groups

#[derive(Clone, Debug, PartialEq)]
pub enum Cg {
    /// `system.slice/NAME.service`
    SystemService(String),
    /// a service of the user's own manager (`user@UID.service/.../NAME.service`, not under `app.slice`)
    UserService(String),
    /// `app.slice/app-….scope` or `app-….service`: started by the desktop as an application (the desktop-file id, with a launcher prefix removed)
    App { id: String, flatpak: bool, snap: bool },
    /// `session.slice`: a part of the login session (compositor, shell, portals)
    Session(String),
    /// `session-N.scope`: started from a login (a terminal, ssh)
    Login,
    /// anything else (containers, the root group)
    Other,
}

/// the unit a path of the control-group tree ends in: `/a/b/c.service` → `c.service`
fn last_unit(path: &str) -> Option<&str> {
    path.rsplit('/').find(|s| s.ends_with(".service") || s.ends_with(".scope"))
}

/// a `/proc/PID/cgroup` file (cgroup v2: one line `0::/path`) → what group the process is in
pub fn parse_cgroup(text: &str) -> Cg {
    let path = text.lines().find_map(|l| l.strip_prefix("0::")).or_else(|| text.lines().find_map(|l| l.splitn(3, ':').nth(2))).unwrap_or("").trim();
    if path.is_empty() || path == "/" {
        return Cg::Other;
    }
    let unit = last_unit(path).unwrap_or("");
    if path.contains("/app.slice/") || unit.starts_with("app-") {
        // app-<launcher>-<id>-<n>.scope, app-flatpak-<id>-<n>.scope, app-<id>@autostart.service
        let stem = unit.trim_end_matches(".scope").trim_end_matches(".service");
        let stem = stem.strip_prefix("app-").unwrap_or(stem);
        let flatpak = stem.starts_with("flatpak-");
        let snap = stem.starts_with("snap.");
        let mut id = stem.to_string();
        for pre in ["flatpak-", "gnome-", "kde-", "niri-", "sway-", "hyprland-", "nemo-", "xdg-", "dbus-"] {
            if let Some(r) = id.strip_prefix(pre) {
                id = r.to_string();
                break;
            }
        }
        // drop the instance counter and `@autostart`
        let id = id.split('@').next().unwrap_or(&id).to_string();
        let id = match id.rsplit_once('-') {
            Some((a, n)) if n.chars().all(|c| c.is_ascii_digit()) && !a.is_empty() => a.to_string(),
            _ => id,
        };
        return Cg::App { id, flatpak, snap };
    }
    if path.contains("/session.slice/") {
        return Cg::Session(unit.to_string());
    }
    if unit.starts_with("session-") && unit.ends_with(".scope") {
        return Cg::Login;
    }
    if path.starts_with("/system.slice/") && unit.ends_with(".service") {
        return Cg::SystemService(unit.to_string());
    }
    if path.contains("/user@") && unit.ends_with(".service") && !unit.starts_with("user@") {
        return Cg::UserService(unit.to_string());
    }
    Cg::Other
}

// ------------------------------------------------------------------ origin

pub fn origin_of(exe: &str, cg: &Cg) -> Origin {
    if exe.is_empty() {
        return match cg {
            Cg::App { flatpak: true, .. } => Origin::Flatpak,
            _ => Origin::Unknown,
        };
    }
    if exe.starts_with("/app/") || exe.contains("/flatpak/") || matches!(cg, Cg::App { flatpak: true, .. }) {
        Origin::Flatpak
    } else if exe.starts_with("/snap/") || matches!(cg, Cg::App { snap: true, .. }) {
        Origin::Snap
    } else if exe.contains(".AppImage") || exe.contains("/.mount_") {
        Origin::AppImage
    } else if exe.starts_with("/opt/") || exe.starts_with("/usr/local/") || exe.contains("/.local/") || exe.contains("/.cargo/") || exe.starts_with("/home/") || exe.starts_with("/tmp/") {
        Origin::Manual
    } else if exe.starts_with("/usr/") || exe.starts_with("/bin/") || exe.starts_with("/sbin/") || exe.starts_with("/lib") {
        Origin::Package
    } else {
        Origin::Unknown
    }
}

/// the application ids of terminal emulators
fn is_terminal_id(id: &str) -> bool {
    let l = id.to_lowercase();
    ["kitty", "alacritty", "foot", "gnome-terminal", "konsole", "wezterm", "xterm", "ghostty", "tilix", "terminator", "ptyxis", "blackbox", "xfce4-terminal", "lxterminal", "terminology", "contour", "urxvt", "rxvt", "st-256color", "console"].iter().any(|t| l == *t || l.starts_with(&format!("{t}.")) || l.contains(&format!("org.gnome.{}", "terminal")) || l.ends_with(t) && l.len() <= t.len() + 12)
}

// ------------------------------------------------------------------ the decision

fn kernel_thread(p: &ProcInfo) -> bool {
    p.exe.is_empty() && p.user == "root" && p.ppid.is_some_and(|pp| pp == 2 || pp == 0) || (p.exe.is_empty() && p.user == "root" && ["kworker", "ksoftirqd", "migration", "rcu_", "kthreadd", "irq/", "cpuhp", "kswapd", "jbd2", "khugepaged", "watchdog"].iter().any(|n| p.name.starts_with(n)))
}

pub fn classify(p: &ProcInfo, cg: &Cg) -> Class {
    let known = knowledge::describe(p);
    let origin = origin_of(&p.exe, cg);
    let mut ev: Vec<String> = vec![];
    let unit = match cg {
        Cg::SystemService(u) | Cg::UserService(u) | Cg::Session(u) => Some(u.clone()),
        _ => None,
    };
    if kernel_thread(p) {
        ev.push("It is a kernel thread: it has no program file and runs inside the kernel.".into());
        return Class { kind: Kind::System, confidence: Confidence::Confirmed, origin: Origin::Kernel, unit: None, evidence: ev };
    }
    // the knowledge base knows this program by name
    let by_name = known.kind != Kind::Unknown && known.safety != knowledge::Safety::Unknown && !known.title.is_empty() && is_named_entry(&p.name);
    // 1. the control group
    match cg {
        // a command run in a terminal lives in the terminal's own application group, so the group alone would call it an application
        Cg::App { id, .. } if is_terminal_id(id) && !p.name.to_lowercase().contains(&id.to_lowercase()) && !(by_name && known.kind == Kind::App) => {
            ev.push(format!("It runs inside the terminal {id}, so it was started from a command line."));
            return Class { kind: Kind::Terminal, confidence: Confidence::Inferred, origin, unit, evidence: ev };
        }
        Cg::App { id, .. } => {
            ev.push(format!("The desktop started it as an application ({id})."));
            let kind = if known.kind == Kind::Helper { Kind::Helper } else if known.kind == Kind::Terminal && by_name { Kind::Terminal } else { Kind::App };
            return Class { kind, confidence: Confidence::Confirmed, origin, unit, evidence: ev };
        }
        Cg::Session(u) => {
            ev.push(format!("It is part of the login session ({u})."));
            return Class { kind: Kind::System, confidence: Confidence::Confirmed, origin, unit, evidence: ev };
        }
        Cg::SystemService(u) => {
            ev.push(format!("It runs as the system service {u}."));
            let kind = if known.kind == Kind::System && by_name { Kind::System } else { Kind::Background };
            return Class { kind, confidence: Confidence::Confirmed, origin, unit, evidence: ev };
        }
        Cg::UserService(u) => {
            ev.push(format!("It runs as your own service {u}."));
            let kind = if known.kind == Kind::System && by_name { Kind::System } else { Kind::Background };
            return Class { kind, confidence: Confidence::Confirmed, origin, unit, evidence: ev };
        }
        Cg::Login => {
            if by_name {
                ev.push("It is a known program.".into());
                return Class { kind: known.kind, confidence: Confidence::Confirmed, origin, unit: None, evidence: ev };
            }
            ev.push("It was started from a login session (a terminal or a remote login).".into());
            return Class { kind: Kind::Terminal, confidence: Confidence::Inferred, origin, unit: None, evidence: ev };
        }
        Cg::Other => {}
    }
    // 2. a known program
    if by_name {
        ev.push("It is a program the monitor knows by name.".into());
        return Class { kind: known.kind, confidence: Confidence::Confirmed, origin, unit: None, evidence: ev };
    }
    // 3. the path, only as a hint
    match origin {
        Origin::Flatpak | Origin::Snap | Origin::AppImage => {
            ev.push(format!("It runs from {}, a packaging format used for applications.", origin.label()));
            Class { kind: if known.kind == Kind::Helper { Kind::Helper } else { Kind::App }, confidence: Confidence::Inferred, origin, unit: None, evidence: ev }
        }
        _ if known.kind == Kind::Helper => {
            ev.push("Its name says it helps another program.".into());
            Class { kind: Kind::Helper, confidence: Confidence::Inferred, origin, unit: None, evidence: ev }
        }
        _ => {
            ev.push(format!("Nothing says what it is for; its file is {}.", if p.exe.is_empty() { "not readable".to_string() } else { p.exe.clone() }));
            Class { kind: Kind::Unknown, confidence: Confidence::Unknown, origin, unit: None, evidence: ev }
        }
    }
}

/// a program the knowledge base has its own entry for (not one of its generic fallbacks)
fn is_named_entry(name: &str) -> bool {
    knowledge::is_known(name)
}

// ------------------------------------------------------------------ grouping

fn rank(k: Kind) -> u8 {
    match k {
        Kind::App => 5,
        Kind::System => 4,
        Kind::Background => 3,
        Kind::Terminal => 2,
        Kind::Helper => 1,
        Kind::Unknown => 0,
    }
}

/// the class of a group of processes (an application and its helpers): taken from the group's own root process, not from whichever helper is biggest, so that a
/// helper never turns an application into "App helper" and a child never changes what its parent is
pub fn group_class(members: &[(&ProcInfo, Class)]) -> Option<Class> {
    let pids: std::collections::HashSet<u32> = members.iter().map(|(p, _)| p.pid).collect();
    let mut roots: Vec<&(&ProcInfo, Class)> = members.iter().filter(|(p, _)| p.ppid.map(|pp| !pids.contains(&pp)).unwrap_or(true)).collect();
    if roots.is_empty() {
        roots = members.iter().collect();
    }
    // among the roots the one with the strongest evidence and the highest class; then the biggest
    roots.sort_by(|a, b| {
        let key = |x: &&(&ProcInfo, Class)| (x.1.confidence == Confidence::Confirmed, rank(x.1.kind), x.0.mem);
        key(b).cmp(&key(a))
    });
    let mut best = roots.first()?.1.clone();
    // a group whose root is only a helper (its parent started elsewhere) is an application if any member is a confirmed application
    if best.kind == Kind::Helper {
        if let Some((_, c)) = members.iter().find(|(_, c)| c.kind == Kind::App && c.confidence == Confidence::Confirmed) {
            best = c.clone();
        }
    }
    Some(best)
}

// ------------------------------------------------------------------ cache

static CACHE: Mutex<Option<HashMap<(u32, u64), Class>>> = Mutex::new(None);

/// classify with the process's real control group, remembered for as long as the process lives (a process never changes group in a way that matters here)
pub fn classify_cached(p: &ProcInfo) -> Class {
    let key = (p.pid, p.start_time);
    if let Ok(g) = CACHE.lock() {
        if let Some(c) = g.as_ref().and_then(|m| m.get(&key)) {
            return c.clone();
        }
    }
    let cg = std::fs::read_to_string(format!("/proc/{}/cgroup", p.pid)).map(|t| parse_cgroup(&t)).unwrap_or(Cg::Other);
    let c = classify(p, &cg);
    if let Ok(mut g) = CACHE.lock() {
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 20_000 {
            m.clear();
        }
        m.insert(key, c.clone());
    }
    c
}

/// which package owns a program file: asked of the package manager, on demand and only for one file (never for the whole list)
pub fn package_of(exe: &str) -> Option<String> {
    if exe.is_empty() || !exe.starts_with('/') {
        return None;
    }
    for (cmd, args) in [("rpm", vec!["-qf", "--qf", "%{NAME}-%{VERSION}", exe]), ("dpkg", vec!["-S", exe]), ("pacman", vec!["-Qqo", exe])] {
        let Ok(o) = std::process::Command::new(cmd).args(&args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output() else { continue };
        if o.status.success() {
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let t = if cmd == "dpkg" { t.split(':').next().unwrap_or("").to_string() } else { t };
            if !t.is_empty() && !t.contains("not owned") {
                return Some(t);
            }
        }
    }
    None
}

/// the real memory an application uses: proportional set size (shared pages divided among the processes sharing them) summed over its processes, from
/// `/proc/PID/smaps_rollup`. Plain RSS counts a library shared by twenty processes twenty times.
pub fn parse_pss(rollup: &str) -> Option<u64> {
    rollup.lines().find_map(|l| l.strip_prefix("Pss:")).and_then(|r| r.trim().trim_end_matches("kB").trim().parse::<u64>().ok()).map(|kb| kb * 1024)
}

pub fn pss_of(pids: &[u32]) -> (u64, usize) {
    let mut total = 0u64;
    let mut read = 0usize;
    for pid in pids {
        if let Some(b) = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok().as_deref().and_then(parse_pss) {
            total += b;
            read += 1;
        }
    }
    (total, read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, name: &str, exe: &str) -> ProcInfo {
        ProcInfo { pid, ppid: Some(ppid), name: name.into(), exe: exe.into(), user: "h".into(), app: name.into(), mem: 1 << 20, ..Default::default() }
    }

    #[test]
    fn control_groups_are_read() {
        assert_eq!(parse_cgroup("0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-niri-firefox-1234.scope\n"), Cg::App { id: "firefox".into(), flatpak: false, snap: false });
        assert_eq!(parse_cgroup("0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-com.spotify.Client-4321.scope\n"), Cg::App { id: "com.spotify.Client".into(), flatpak: true, snap: false });
        assert_eq!(parse_cgroup("0::/system.slice/cups.service\n"), Cg::SystemService("cups.service".into()));
        assert_eq!(parse_cgroup("0::/user.slice/user-1000.slice/user@1000.service/session.slice/pipewire.service\n"), Cg::Session("pipewire.service".into()));
        assert_eq!(parse_cgroup("0::/user.slice/user-1000.slice/session-3.scope\n"), Cg::Login);
        assert_eq!(parse_cgroup("0::/user.slice/user-1000.slice/user@1000.service/syncthing.service\n"), Cg::UserService("syncthing.service".into()));
        assert_eq!(parse_cgroup("0::/\n"), Cg::Other);
        assert_eq!(parse_cgroup(""), Cg::Other);
    }

    #[test]
    fn a_program_in_usr_bin_is_not_an_application_just_because_of_where_it_lives() {
        let c = classify(&p(10, 1, "mysteryd", "/usr/bin/mysteryd"), &Cg::Other);
        assert_eq!((c.kind, c.confidence), (Kind::Unknown, Confidence::Unknown), "the path alone does not decide");
        assert_eq!(c.origin, Origin::Package);
    }

    #[test]
    fn the_control_group_decides_application_versus_service() {
        let app = classify(&p(10, 1, "someapp", "/usr/bin/someapp"), &Cg::App { id: "someapp".into(), flatpak: false, snap: false });
        assert_eq!((app.kind, app.confidence), (Kind::App, Confidence::Confirmed));
        let svc = classify(&p(11, 1, "someapp", "/usr/bin/someapp"), &Cg::SystemService("someapp.service".into()));
        assert_eq!((svc.kind, svc.confidence), (Kind::Background, Confidence::Confirmed), "the same program as a system service is a service");
        assert_eq!(svc.unit.as_deref(), Some("someapp.service"));
        let sess = classify(&p(12, 1, "waybar", "/usr/bin/waybar"), &Cg::Session("waybar.service".into()));
        assert_eq!(sess.kind, Kind::System);
    }

    #[test]
    fn kernel_threads_are_the_systems_and_flatpaks_are_apps() {
        let k = classify(&ProcInfo { pid: 5, ppid: Some(2), name: "kworker/1:1".into(), user: "root".into(), ..Default::default() }, &Cg::Other);
        assert_eq!((k.kind, k.origin, k.confidence), (Kind::System, Origin::Kernel, Confidence::Confirmed));
        let f = classify(&p(20, 1, "zzapp", "/app/extra/zzapp"), &Cg::Other);
        assert_eq!((f.kind, f.origin, f.confidence), (Kind::App, Origin::Flatpak, Confidence::Inferred));
        let t = classify(&p(30, 1, "python3", "/usr/bin/python3"), &Cg::Login);
        assert_eq!((t.kind, t.confidence), (Kind::Terminal, Confidence::Inferred));
    }

    #[test]
    fn a_command_run_in_a_terminal_is_a_command_not_an_application() {
        let kitty = Cg::App { id: "kitty".into(), flatpak: false, snap: false };
        let sleep = classify(&p(40, 30, "sleep", "/usr/bin/sleep"), &kitty);
        assert_eq!((sleep.kind, sleep.confidence), (Kind::Terminal, Confidence::Inferred), "it lives in the terminal's group but it is not the terminal");
        let term = classify(&p(30, 1, "kitty", "/usr/bin/kitty"), &kitty);
        assert_eq!(term.kind, Kind::App, "the terminal itself is an application");
        let editor = classify(&p(41, 30, "code", "/usr/share/code/code"), &kitty);
        assert_eq!(editor.kind, Kind::App, "a program the monitor knows as an application stays one even when started from a terminal");
    }

    #[test]
    fn a_group_takes_its_class_from_its_root_not_from_its_biggest_helper() {
        let main = p(100, 1, "firefox", "/usr/lib64/firefox/firefox");
        let mut helper = p(101, 100, "Isolated Web Co", "/usr/lib64/firefox/firefox");
        helper.mem = 900 << 20;
        let cg = Cg::App { id: "firefox".into(), flatpak: false, snap: false };
        let members = vec![(&main, classify(&main, &cg)), (&helper, classify(&helper, &Cg::App { id: "firefox".into(), flatpak: false, snap: false }))];
        assert_eq!(members[1].1.kind, Kind::Helper, "the helper alone is a helper");
        let g = group_class(&members).unwrap();
        assert_eq!(g.kind, Kind::App, "the group is the application");
        // a group whose only root is a helper still becomes an application when a member is a confirmed one
        let orphan = vec![(&helper, members[1].1.clone()), (&main, Class { kind: Kind::App, ..members[0].1.clone() })];
        assert_eq!(group_class(&[(&helper, orphan[0].1.clone())]).unwrap().kind, Kind::Helper);
    }

    #[test]
    fn pss_is_read_from_smaps_rollup() {
        assert_eq!(parse_pss("00400000-ff Rss: 1000 kB\nPss:                 512 kB\nPss_Anon: 5 kB\n"), Some(512 * 1024));
        assert_eq!(parse_pss("nothing"), None);
        let (_, read) = pss_of(&[std::process::id()]);
        assert_eq!(read, 1, "our own process can always be read");
    }
}
