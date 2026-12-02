//! The names of the icons the explanations use. Data only: the app draws them.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Overview,
    Health,
    Processes,
    Performance,
    Startup,
    Storage,
    Network,
    Diagnostics,
    Good,
    Note,
    Warn,
    Bad,
    Cpu,
    Memory,
    Battery,
    System,
    Cleanup,
    History,
}
