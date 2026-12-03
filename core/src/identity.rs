//! Application identity: one answer to "which application is this process part of, and what is it called", used by every page, so the same application has the same
//! name and the same totals everywhere. The evidence, strongest first:
//!
//! 1. a Flatpak or Snap id in the control group;
//! 2. the control group's application id when a launcher entry (a `.desktop` file) has that id;
//! 3. a launcher entry whose command is this process's program (matched by full path, or by program name when only one entry uses it);
//! 4. a helper: the process's parent has an identity and shares its program or its program's folder (Firefox's tabs, VS Code's renderers);
//! 5. nothing better: the program's own name (never a control-group name like `sh`).
//!
//! The display name is the launcher entry's `Name=` ("Visual Studio Code"), so a person sees what they see in their launcher.

use crate::data::ProcInfo;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// the launcher id: the file name without `.desktop`
    pub id: String,
    pub name: String,
    pub exec: String,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Package,
    LauncherId,
    LauncherCommand,
    Parent,
    Program,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    /// stable key for grouping
    pub id: String,
    /// what a person calls it
    pub name: String,
    pub source: Source,
    /// the launcher entry that names it, when there is one
    pub entry: Option<Entry>,
}

#[derive(Default, Debug)]
pub struct Index {
    by_id: HashMap<String, Entry>,
    by_path: HashMap<String, String>,
    by_base: HashMap<String, Option<String>>,
}

/// `Name=`, `Exec=`, `NoDisplay=` and `Hidden=` of the main section of a launcher file
pub fn parse_desktop(id: &str, text: &str) -> Option<Entry> {
    let (mut name, mut exec, mut hidden, mut typ) = (String::new(), String::new(), false, String::new());
    let mut in_main = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_main = t == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        if let Some(v) = t.strip_prefix("Name=") {
            name = v.trim().to_string();
        } else if let Some(v) = t.strip_prefix("Exec=") {
            exec = v.trim().to_string();
        } else if t == "NoDisplay=true" || t == "Hidden=true" {
            hidden = true;
        } else if let Some(v) = t.strip_prefix("Type=") {
            typ = v.trim().to_string();
        }
    }
    if name.is_empty() || exec.is_empty() || (!typ.is_empty() && typ != "Application") {
        return None;
    }
    Some(Entry { id: id.to_string(), name, exec, visible: !hidden })
}

/// the program a launcher command starts: the first word that is not `env`, a variable assignment or a flag; `%u`-style placeholders and quotes removed
pub fn exec_program(exec: &str) -> Option<String> {
    let mut words = exec.split_whitespace().map(|w| w.trim_matches('"'));
    loop {
        let w = words.next()?;
        if w == "env" || w.contains('=') && !w.starts_with('/') || w.starts_with('-') {
            continue;
        }
        if w.starts_with('%') {
            return None;
        }
        return Some(w.to_string());
    }
}

/// `\x2d` and the other escapes systemd puts in unit names
pub fn unescape_unit(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() + 0 && b[i + 1] == b'x' {
            if let Ok(n) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                out.push(n as char);
                i += 4;
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

/// programs that are run *through*: a launcher whose command is one of these identifies nothing by it
const GENERIC: &[&str] = &["sh", "bash", "dash", "zsh", "fish", "env", "python", "python3", "perl", "ruby", "node", "java", "flatpak", "snap", "xdg-open", "gtk-launch", "systemd-run", "gio", "dbus-send", "pkexec", "sudo"];

fn base(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

impl Index {
    pub fn build(entries: Vec<Entry>) -> Index {
        let mut ix = Index::default();
        let mut entries = entries;
        // visible launchers win over hidden ones, then by id, so the result does not depend on the order files were read in
        entries.sort_by(|a, b| b.visible.cmp(&a.visible).then(a.id.cmp(&b.id)));
        for e in entries {
            let id = e.id.to_lowercase();
            if let Some(p) = exec_program(&e.exec) {
                // a launcher that starts an interpreter or a wrapper says nothing about the program that is run through it
                if GENERIC.contains(&base(&p)) {
                    ix.by_id.entry(id).or_insert(e);
                    continue;
                }
                if p.starts_with('/') {
                    ix.by_path.entry(p.clone()).or_insert_with(|| id.clone());
                }
                let b = base(&p).to_string();
                // a program name used by two different entries is ambiguous and is not used to identify anything
                ix.by_base.entry(b).and_modify(|v| {
                    if v.as_deref() != Some(id.as_str()) {
                        *v = None
                    }
                }).or_insert(Some(id.clone()));
            }
            ix.by_id.entry(id).or_insert(e);
        }
        ix
    }

    pub fn load() -> Index {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut dirs: Vec<String> = vec![format!("{home}/.local/share/applications"), format!("{home}/.local/share/flatpak/exports/share/applications"), "/var/lib/flatpak/exports/share/applications".into()];
        for d in std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into()).split(':').filter(|d| !d.is_empty()) {
            dirs.push(format!("{d}/applications"));
        }
        let mut seen = HashSet::new();
        let mut entries = vec![];
        for d in dirs {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                let Some(id) = name.strip_suffix(".desktop") else { continue };
                if !seen.insert(id.to_string()) {
                    continue; // an earlier directory (the user's own) overrides a later one
                }
                if let Some(e) = std::fs::read_to_string(f.path()).ok().and_then(|t| parse_desktop(id, &t)) {
                    entries.push(e);
                }
            }
        }
        Index::build(entries)
    }

    pub fn by_id(&self, id: &str) -> Option<&Entry> {
        self.by_id.get(&id.to_lowercase())
    }

    /// the launcher entry a program belongs to, by its full path or (when unambiguous) its name
    pub fn by_program(&self, exe: &str) -> Option<&Entry> {
        if exe.is_empty() {
            return None;
        }
        let id = self.by_path.get(exe).or_else(|| self.by_base.get(base(exe)).and_then(|v| v.as_ref()))?;
        self.by_id.get(id)
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }
}

/// the launcher entries, read once and again every minute (launchers are installed rarely, and reading a few hundred small files each second would not be light)
pub fn shared_index() -> std::sync::Arc<Index> {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    static IX: Mutex<Option<(Instant, Arc<Index>)>> = Mutex::new(None);
    let mut g = IX.lock().unwrap();
    if let Some((t, ix)) = g.as_ref() {
        if t.elapsed() < Duration::from_secs(60) {
            return ix.clone();
        }
    }
    let ix = Arc::new(Index::load());
    *g = Some((Instant::now(), ix.clone()));
    ix
}

/// the control group's application id, from its unit name: `app-niri-firefox-123.scope` → `firefox`, `app-flatpak-org.x.Y-4.scope` → (`org.x.Y`, flatpak)
pub fn cgroup_app_id(cg: &crate::classify::Cg) -> Option<(String, bool, bool)> {
    match cg {
        crate::classify::Cg::App { id, flatpak, snap } => Some((unescape_unit(id), *flatpak, *snap)),
        _ => None,
    }
}

fn same_family(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || std::path::Path::new(a).parent() == std::path::Path::new(b).parent() && std::path::Path::new(a).parent().is_some_and(|p| p.components().count() >= 3)
}

/// resolve one process. `parent` is its parent process and that parent's identity, when known.
pub fn resolve(p: &ProcInfo, cg_app: Option<(String, bool, bool)>, ix: &Index, parent: Option<(&ProcInfo, &Identity)>) -> Identity {
    let entry_identity = |e: &Entry, source: Source| Identity { id: e.id.to_lowercase(), name: e.name.clone(), source, entry: Some(e.clone()) };
    if let Some((id, flatpak, snap)) = &cg_app {
        if let Some(e) = ix.by_id(id) {
            // a sandbox's group is the application's; a plain launcher's group also holds whatever the application started (a game's installer, a command run in a
            // terminal), so there the group only counts for the application's own program
            let own_program = exec_program(&e.exec).is_some_and(|x| base(&x) == base(&p.exe) && !GENERIC.contains(&base(&x)));
            if *flatpak || *snap || own_program {
                return entry_identity(e, if *flatpak || *snap { Source::Package } else { Source::LauncherId });
            }
        }
        if *flatpak || *snap {
            // a sandboxed application with no exported launcher: its id is still its identity
            let name = id.rsplit('.').next().unwrap_or(id).to_string();
            return Identity { id: id.to_lowercase(), name, source: Source::Package, entry: None };
        }
    }
    if let Some(e) = ix.by_program(&p.exe) {
        return entry_identity(e, Source::LauncherCommand);
    }
    if let Some((pp, pid)) = parent {
        if pid.entry.is_some() && same_family(&p.exe, &pp.exe) {
            return Identity { source: Source::Parent, ..pid.clone() };
        }
    }
    let name = if p.name.is_empty() { base(&p.exe).to_string() } else { p.name.clone() };
    Identity { id: format!("program:{}", name.to_lowercase()), name, source: Source::Program, entry: None }
}

/// all processes at once: parents are resolved before their children, so a helper finds its application whatever the order of the list
pub fn resolve_all(procs: &[ProcInfo], cg_of: &dyn Fn(&ProcInfo) -> Option<(String, bool, bool)>, ix: &Index) -> Vec<Identity> {
    let by_pid: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let mut out: Vec<Option<Identity>> = vec![None; procs.len()];
    fn go(i: usize, procs: &[ProcInfo], by_pid: &HashMap<u32, usize>, cg_of: &dyn Fn(&ProcInfo) -> Option<(String, bool, bool)>, ix: &Index, out: &mut Vec<Option<Identity>>, depth: u8) -> Identity {
        if let Some(x) = &out[i] {
            return x.clone();
        }
        let p = &procs[i];
        let parent = p.ppid.and_then(|pp| by_pid.get(&pp).copied()).filter(|&j| j != i && depth < 12).map(|j| (j, go(j, procs, by_pid, cg_of, ix, out, depth + 1)));
        let id = resolve(p, cg_of(p), ix, parent.as_ref().map(|(j, id)| (&procs[*j], id)));
        out[i] = Some(id.clone());
        id
    }
    for i in 0..procs.len() {
        go(i, procs, &by_pid, cg_of, ix, &mut out, 0);
    }
    out.into_iter().map(|x| x.unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::Cg;

    fn entry(id: &str, name: &str, exec: &str) -> Entry {
        Entry { id: id.into(), name: name.into(), exec: exec.into(), visible: true }
    }

    fn p(pid: u32, ppid: u32, name: &str, exe: &str) -> ProcInfo {
        ProcInfo { pid, ppid: Some(ppid), name: name.into(), exe: exe.into(), ..Default::default() }
    }

    fn index() -> Index {
        Index::build(vec![entry("firefox", "Firefox Web Browser", "firefox %u"), entry("code", "Visual Studio Code", "/usr/share/code/code --unity-launch %F"), entry("com.microsoft.VSCode", "Visual Studio Code", "flatpak run com.microsoft.VSCode"), entry("a", "App A", "env X=1 shared-tool %f"), entry("b", "App B", "shared-tool --b")])
    }

    #[test]
    fn launcher_files_are_read() {
        let e = parse_desktop("firefox", "[Desktop Entry]\nName=Firefox\nName[ru]=Файрфокс\nExec=firefox %u\nType=Application\n[Desktop Action x]\nName=New window\nExec=firefox -n\n").unwrap();
        assert_eq!((e.name.as_str(), e.exec.as_str(), e.visible), ("Firefox", "firefox %u", true));
        assert!(!parse_desktop("x", "[Desktop Entry]\nName=X\nExec=x\nNoDisplay=true\n").unwrap().visible);
        assert!(parse_desktop("x", "[Desktop Entry]\nName=X\nType=Link\nExec=x\n").is_none());
        assert_eq!(exec_program("env FOO=1 /usr/bin/x --flag %u").as_deref(), Some("/usr/bin/x"));
        assert_eq!(exec_program("\"/opt/a b/x\" %f"), Some("/opt/a".into()), "a quoted path with a space is not supported and is cut at the space, not mis-identified");
        assert_eq!(unescape_unit("nemo\\x2dfiles"), "nemo-files");
    }

    #[test]
    fn firefox_and_its_helpers_are_one_application_with_its_launcher_name() {
        let ix = index();
        let main = p(100, 1, "firefox", "/usr/lib64/firefox/firefox");
        let tab = p(101, 100, "Isolated Web Co", "/usr/lib64/firefox/firefox");
        let crash = p(102, 100, "crashhelper", "/usr/lib64/firefox/crashhelper");
        let sh = Some(("sh".to_string(), false, false));
        let ids = resolve_all(&[main.clone(), tab.clone(), crash.clone()], &|_| sh.clone(), &ix);
        assert!(ids.iter().all(|i| i.name == "Firefox Web Browser"), "{ids:?}");
        assert_eq!(ids[0].source, Source::LauncherCommand);
        assert_eq!(ids[2].source, Source::Parent, "a helper with another program in the same folder follows its parent");
        // the order of the list does not matter
        let ids2 = resolve_all(&[crash, tab, main], &|_| sh.clone(), &ix);
        assert!(ids2.iter().all(|i| i.name == "Firefox Web Browser"));
    }

    #[test]
    fn a_control_group_name_like_sh_is_never_an_identity() {
        let ix = index();
        let x = resolve(&p(5, 1, "mytool", "/usr/bin/mytool"), Some(("sh".into(), false, false)), &ix, None);
        assert_eq!((x.name.as_str(), x.source), ("mytool", Source::Program));
    }

    #[test]
    fn the_launcher_id_in_the_control_group_and_flatpak_ids_decide() {
        let ix = index();
        let a = resolve(&p(5, 1, "code", "/app/extra/code"), Some(("com.microsoft.VSCode".into(), true, false)), &ix, None);
        assert_eq!((a.name.as_str(), a.source), ("Visual Studio Code", Source::Package));
        let b = resolve(&p(6, 1, "thing", "/app/bin/thing"), Some(("org.example.Thing".into(), true, false)), &ix, None);
        assert_eq!((b.name.as_str(), b.id.as_str()), ("Thing", "org.example.thing"));
        let c = resolve(&p(7, 1, "code", "/usr/share/code/code"), None, &ix, None);
        assert_eq!(c.name, "Visual Studio Code");
    }

    #[test]
    fn what_an_application_started_is_not_part_of_it() {
        let ix = Index::build(vec![entry("nemo-files", "Files", "nemo-files %U")]);
        let files = resolve(&p(1, 0, "nemo-files", "/home/h/.local/bin/nemo-files"), Some(("nemo-files".into(), false, false)), &ix, None);
        assert_eq!(files.name, "Files");
        let installer = resolve(&p(2, 1, "Setup.tmp", "/home/h/runners/wine-preloader"), Some(("nemo-files".into(), false, false)), &ix, Some((&p(1, 0, "nemo-files", "/home/h/.local/bin/nemo-files"), &files)));
        assert_eq!((installer.name.as_str(), installer.source), ("Setup.tmp", Source::Program), "it lives in the application's control group but is its own program");
    }

    #[test]
    fn a_program_name_shared_by_two_launchers_identifies_nothing() {
        let ix = index();
        let x = resolve(&p(9, 1, "shared-tool", "/usr/bin/shared-tool"), None, &ix, None);
        assert_eq!(x.source, Source::Program, "ambiguous: not guessed");
    }

    #[test]
    fn a_helper_must_share_its_parents_program_family() {
        let ix = index();
        let parent_id = resolve(&p(100, 1, "firefox", "/usr/lib64/firefox/firefox"), None, &ix, None);
        let parent = p(100, 1, "firefox", "/usr/lib64/firefox/firefox");
        let unrelated = resolve(&p(200, 100, "wine-preloader", "/home/h/.local/share/runners/wine/wine-preloader"), None, &ix, Some((&parent, &parent_id)));
        assert_eq!(unrelated.source, Source::Program, "a program the parent merely started is not part of the parent");
    }

    #[test]
    fn the_real_launchers_of_this_machine_load() {
        let ix = Index::load();
        assert!(ix.len() > 10, "{}", ix.len());
    }
}
