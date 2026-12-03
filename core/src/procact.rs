//! Safe actions on a process: end, force-end, pause, resume, lower priority. The policy is a pure function (testable without touching a process):
//! PID 0 and 1, the monitor itself and processes the knowledge base marks "never" are refused, and a process owned by someone else is refused with the reason
//! (no privilege is asked for here). The actions go through `kill` and `renice`, so no extra libraries are linked.

use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    End,
    ForceEnd,
    Pause,
    Resume,
    /// niceness to set (only raising it, i.e. being nicer, needs no privilege)
    Nice(i32),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    System,
    Itself,
    Protected,
    NotYours,
    BadNice,
    /// a zombie: the program has already ended, only its table entry is left
    Finished,
}

impl Refusal {
    pub fn text(&self) -> &'static str {
        match self {
            Refusal::System => "This is the system's first process: ending it would end the session.",
            Refusal::Itself => "That is this monitor.",
            Refusal::Protected => "This is a critical part of the desktop or system: stopping it would crash or log you out.",
            Refusal::NotYours => "Another user owns this process, and this monitor does not ask for administrator rights.",
            Refusal::BadNice => "Priority can only be lowered here (0 to 19).",
            Refusal::Finished => "This program has already finished: only its entry is left until its parent collects it. There is nothing to end, pause or slow down.",
        }
    }
}

pub fn check(a: Action, pid: u32, me: u32, owner_uid: Option<u32>, my_uid: u32, protected: bool) -> Result<(), Refusal> {
    check_state(a, pid, me, owner_uid, my_uid, protected, false)
}

pub fn check_state(a: Action, pid: u32, me: u32, owner_uid: Option<u32>, my_uid: u32, protected: bool, zombie: bool) -> Result<(), Refusal> {
    if zombie && pid > 1 && pid != me {
        return Err(Refusal::Finished);
    }
    if pid <= 1 {
        return Err(Refusal::System);
    }
    if pid == me {
        return Err(Refusal::Itself);
    }
    if protected {
        return Err(Refusal::Protected);
    }
    if owner_uid != Some(my_uid) {
        return Err(Refusal::NotYours);
    }
    if let Action::Nice(n) = a {
        if !(0..=19).contains(&n) {
            return Err(Refusal::BadNice);
        }
    }
    Ok(())
}

fn sh(cmd: &str, args: &[String]) -> Result<(), String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

pub fn run(a: Action, pid: u32) -> Result<(), String> {
    let p = pid.to_string();
    match a {
        Action::End => sh("kill", &["-TERM".into(), p]),
        Action::ForceEnd => sh("kill", &["-KILL".into(), p]),
        Action::Pause => sh("kill", &["-STOP".into(), p]),
        Action::Resume => sh("kill", &["-CONT".into(), p]),
        Action::Nice(n) => sh("renice", &["-n".into(), n.to_string(), "-p".into(), p]),
    }
}

pub fn my_uid() -> u32 {
    std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(u32::MAX)
}

pub fn owner_of(pid: u32) -> Option<u32> {
    std::fs::metadata(format!("/proc/{pid}")).ok().map(|m| std::os::unix::fs::MetadataExt::uid(&m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_refuses_what_would_end_the_session_or_belongs_to_someone_else() {
        let ok = |a, pid, owner, prot| check(a, pid, 500, owner, 1000, prot);
        assert_eq!(ok(Action::End, 1, Some(1000), false), Err(Refusal::System));
        assert_eq!(ok(Action::End, 0, Some(1000), false), Err(Refusal::System));
        assert_eq!(ok(Action::ForceEnd, 500, Some(1000), false), Err(Refusal::Itself));
        assert_eq!(ok(Action::End, 800, Some(1000), true), Err(Refusal::Protected));
        assert_eq!(ok(Action::End, 800, Some(0), false), Err(Refusal::NotYours));
        assert_eq!(ok(Action::End, 800, None, false), Err(Refusal::NotYours), "an unknown owner is not assumed to be you");
        assert_eq!(ok(Action::Nice(-5), 800, Some(1000), false), Err(Refusal::BadNice));
        assert_eq!(ok(Action::Nice(20), 800, Some(1000), false), Err(Refusal::BadNice));
        assert_eq!(ok(Action::Nice(10), 800, Some(1000), false), Ok(()));
        assert_eq!(ok(Action::Pause, 800, Some(1000), false), Ok(()));
        assert_eq!(check_state(Action::ForceEnd, 800, 500, Some(1000), 1000, false, true), Err(Refusal::Finished), "a zombie cannot be ended: it has already ended");
    }

    #[test]
    fn pause_resume_nice_and_end_work_on_a_real_process_of_ours() {
        let mut c = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = c.id();
        assert_eq!(owner_of(pid), Some(my_uid()));
        run(Action::Pause, pid).unwrap();
        let state = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap().rsplit(')').next().unwrap().trim().chars().next().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(state(pid), 'T', "stopped");
        run(Action::Resume, pid).unwrap();
        run(Action::Nice(7), pid).unwrap();
        run(Action::End, pid).unwrap();
        assert!(c.wait().is_ok());
        assert!(run(Action::End, pid).is_err(), "a process that has gone is an error, not a success");
    }
}
