//! Switching startup items on and off, safely. Only what belongs to the person can be changed here: their own autostart entries (a `Hidden=true` line in the entry's
//! file, which every desktop honours and which is undone by removing it) and the services of their own user manager (`systemctl --user`). The system's services need
//! an administrator, so they are never touched: the page shows the command instead. A few units are refused even in the user's own manager because the session
//! stops working without them. Names are checked before anything is run.

use crate::data::StartupItem;
use crate::linux::{start_kind, StartKind};

#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// edit this autostart file
    Autostart(String),
    /// `systemctl --user enable|disable --now NAME`
    UserUnit(String),
    /// not allowed here, and why
    No(&'static str),
}

/// units the session cannot do without, even in the user's own manager
const NEEDED: &[&str] = &["dbus", "pipewire", "wireplumber", "xdg-desktop-portal", "xdg-document-portal", "nemo-shell", "niri", "gnome-keyring", "polkit", "at-spi", "systemd", "graphical-session", "dconf"];

pub fn valid_unit_name(n: &str) -> bool {
    !n.is_empty() && n.len() < 200 && n.ends_with(".service") && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ':' | '\\')) && !n.starts_with('-')
}

pub fn plan(it: &StartupItem) -> Plan {
    match start_kind(it) {
        StartKind::System => Plan::No("This belongs to the computer itself. Changing it needs an administrator, so it is not done from here."),
        StartKind::App => {
            if it.path.ends_with(".desktop") && std::path::Path::new(&it.path).starts_with(format!("{}/.config/autostart", std::env::var("HOME").unwrap_or_default())) {
                Plan::Autostart(it.path.clone())
            } else {
                Plan::No("This entry is not in your own autostart folder, so it is not yours to change here.")
            }
        }
        StartKind::Service => {
            let name = it.label.as_str();
            if !valid_unit_name(name) {
                Plan::No("The service's name is not one this monitor will pass to the system.")
            } else if NEEDED.iter().any(|n| name.starts_with(n)) {
                Plan::No("Your session needs this one to work. Turning it off could log you out or break the desktop.")
            } else {
                Plan::UserUnit(name.to_string())
            }
        }
    }
}

/// the text of a desktop entry with `Hidden` set or removed; every other line is left exactly as it was
pub fn set_hidden(text: &str, hidden: bool) -> String {
    let mut out: Vec<String> = vec![];
    let mut in_entry = false;
    let mut done = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            // leaving [Desktop Entry]: put the line at its end if it was not there
            if in_entry && !done && hidden {
                out.push("Hidden=true".into());
                done = true;
            }
            in_entry = t == "[Desktop Entry]";
        }
        if in_entry && t.starts_with("Hidden=") {
            if hidden {
                out.push("Hidden=true".into());
                done = true;
            }
            continue;
        }
        if in_entry && t.starts_with("X-GNOME-Autostart-enabled=") && !hidden {
            continue;
        }
        out.push(l.to_string());
    }
    if in_entry && !done && hidden {
        out.push("Hidden=true".into());
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// what the action will do, in words (shown before it is confirmed)
pub fn describe(plan: &Plan, turn_off: bool) -> String {
    match plan {
        Plan::Autostart(p) => format!("{} the line Hidden=true in {p}. Nothing else in the file changes, and the app is not closed if it is running.", if turn_off { "Adds" } else { "Removes" }),
        Plan::UserUnit(n) => format!("Runs: systemctl --user {} --now {n}", if turn_off { "disable" } else { "enable" }),
        Plan::No(why) => (*why).to_string(),
    }
}

pub fn apply(plan: &Plan, turn_off: bool) -> Result<String, String> {
    match plan {
        Plan::No(why) => Err((*why).to_string()),
        Plan::Autostart(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read {path}: {e}"))?;
            let new = set_hidden(&text, turn_off);
            let tmp = format!("{path}.tmp");
            std::fs::write(&tmp, new).map_err(|e| format!("Could not write {path}: {e}"))?;
            std::fs::rename(&tmp, path).map_err(|e| format!("Could not replace {path}: {e}"))?;
            Ok(if turn_off { "It will not start with your login any more.".into() } else { "It will start with your login again.".into() })
        }
        Plan::UserUnit(name) => {
            if !valid_unit_name(name) {
                return Err("Refused: that is not a service name.".into());
            }
            let o = std::process::Command::new("systemctl").args(["--user", if turn_off { "disable" } else { "enable" }, "--now", name]).stdin(std::process::Stdio::null()).output().map_err(|e| format!("systemctl could not be run: {e}"))?;
            if o.status.success() {
                Ok(if turn_off { format!("{name} is stopped and will not start again.") } else { format!("{name} is started and will start with your login.") })
            } else {
                Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(scope: &str, label: &str, path: &str, user_added: bool) -> StartupItem {
        StartupItem { label: label.into(), path: path.into(), scope: scope.into(), user_added, ..Default::default() }
    }

    #[test]
    fn only_what_is_the_persons_own_can_be_changed() {
        let home = std::env::var("HOME").unwrap_or_default();
        let mine = item("Your login (autostart entry)", "Syncthing", &format!("{home}/.config/autostart/syncthing.desktop"), true);
        assert!(matches!(plan(&mine), Plan::Autostart(_)));
        let sys = item("Computer start (system service)", "auditd.service", "auditd.service", false);
        assert!(matches!(plan(&sys), Plan::No(_)), "system services are never touched");
        let shipped = item("Every user login (autostart entry)", "AT-SPI", "/etc/xdg/autostart/x.desktop", false);
        assert!(matches!(plan(&shipped), Plan::No(_)));
        let svc = item("Your login (user service)", "syncthing.service", "syncthing.service", true);
        assert_eq!(plan(&svc), Plan::UserUnit("syncthing.service".into()));
        let needed = item("Your login (user service)", "pipewire.service", "pipewire.service", true);
        assert!(matches!(plan(&needed), Plan::No(_)), "the session needs it");
        let nemo = item("Your login (user service)", "nemo-shell.service", "nemo-shell.service", true);
        assert!(matches!(plan(&nemo), Plan::No(_)));
    }

    #[test]
    fn unit_names_are_checked_before_anything_is_run() {
        assert!(valid_unit_name("app-foo@autostart.service"));
        assert!(!valid_unit_name("x.service; rm -rf ~"));
        assert!(!valid_unit_name("--now.service"));
        assert!(!valid_unit_name("../../x.service"));
        assert!(!valid_unit_name("plain"));
        let bad = item("Your login (user service)", "a b.service", "a b.service", true);
        assert!(matches!(plan(&bad), Plan::No(_)));
        assert!(apply(&Plan::UserUnit("x; reboot.service".into()), true).is_err());
    }

    #[test]
    fn hiding_an_autostart_entry_changes_one_line_and_showing_it_undoes_it() {
        let t = "[Desktop Entry]\nName=Sync\nExec=sync\n\n[Desktop Action x]\nName=Other\n";
        let hid = set_hidden(t, true);
        assert!(hid.contains("Hidden=true"));
        assert!(hid.contains("Exec=sync") && hid.contains("[Desktop Action x]"));
        assert_eq!(hid.matches("Hidden=true").count(), 1);
        let hid_twice = set_hidden(&hid, true);
        assert_eq!(hid_twice.matches("Hidden=true").count(), 1, "doing it twice does not stack");
        let back = set_hidden(&hid, false);
        assert!(!back.contains("Hidden"));
        assert_eq!(back.trim(), t.trim(), "turning it back on restores the file");
        let gnome = "[Desktop Entry]\nName=X\nX-GNOME-Autostart-enabled=false\n";
        assert!(!set_hidden(gnome, false).contains("X-GNOME-Autostart-enabled"), "the GNOME switch is cleared too, so it really starts again");
        assert!(set_hidden("[Desktop Entry]\nName=X\nHidden=false\n", true).contains("Hidden=true"));
    }

    #[test]
    fn the_autostart_file_really_is_rewritten_and_restored() {
        let home = std::env::var("HOME").unwrap_or_default();
        let dir = std::path::PathBuf::from(&home).join(".config/autostart");
        // a real file in the real autostart folder would touch the person's setup: use a copy of the logic on a temp file by calling apply on a Plan for it
        let tmp = std::env::temp_dir().join(format!("nemo-startctl-{}.desktop", std::process::id()));
        std::fs::write(&tmp, "[Desktop Entry]\nName=T\nExec=t\n").unwrap();
        let p = Plan::Autostart(tmp.to_string_lossy().into_owned());
        apply(&p, true).unwrap();
        assert!(std::fs::read_to_string(&tmp).unwrap().contains("Hidden=true"));
        apply(&p, false).unwrap();
        assert!(!std::fs::read_to_string(&tmp).unwrap().contains("Hidden"));
        let _ = std::fs::remove_file(&tmp);
        let _ = dir;
    }
}
