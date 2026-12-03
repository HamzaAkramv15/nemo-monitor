//! Nemo Monitor's core: everything that is not a window. The collectors read the machine, the history keeps what they read, the diagnostics and the
//! explanations say what it means, `nemo` asks the desktop about its own health. The app (a separate crate) only draws this.
//! Nothing in here may depend on a UI crate: `cargo tree -p nemo-monitor-core` shows no egui, and a test checks it.

pub mod anomaly;
pub mod changes;
pub mod classify;
pub mod cleanup;
pub mod collect;
pub mod crashes;
pub mod data;
pub mod diagnostics;
pub mod events;
pub mod history;
pub mod hub;
pub mod identity;
pub mod icon;
pub mod investigate;
pub mod knowledge;
pub mod level;
pub mod memstate;
pub mod metric;
pub mod linux;
pub mod nemo;
pub mod peak;
pub mod prefs;
pub mod procact;
pub mod recorder;
pub mod report;
pub mod state;
pub mod startctl;
pub mod store;
pub mod volumes;
pub mod why;

#[cfg(test)]
mod tests {
    /// the promise in the header: no UI crate among the core's dependencies
    #[test]
    fn the_core_has_no_ui_dependency() {
        let manifest = include_str!("../Cargo.toml");
        for ui in ["egui", "eframe", "winit", "wgpu", "glow", "image"] {
            assert!(!manifest.contains(ui), "{ui} must not be a dependency of the core");
        }
    }
}
