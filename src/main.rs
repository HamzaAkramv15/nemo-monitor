mod app;
mod linux;
mod nemo;
mod data;
mod cleanup;
mod crashes;
mod diagnostics;
mod glossary;
mod history;
mod icons;
mod knowledge;
mod level;
mod state;
mod table;
mod theme;
mod ui;
mod report;
mod why;
mod widgets;

/// Headless background recorder (`Nemo Monitor --collect`): samples the system once a minute.
fn collect_forever() -> ! {
    use std::sync::{Arc, Mutex};
    let shared: data::SharedRef = Arc::new(Mutex::new(data::Shared::default()));
    data::spawn(shared.clone(), None);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        if let Ok(mut g) = shared.lock() {
            if let Some(s) = g.snap.clone() {
                history::append_sample(&history::Sample::from_now(&s, &g.slow));
            }
            if g.usage.dirty {
                g.usage.save();
            }
        }
        history::touch_collector_lock();
    }
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--collect") {
        collect_forever();
    }
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Nemo Monitor")
            .with_app_id("nemo-monitor")
            .with_decorations(false)
            .with_transparent(true)
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("Nemo Monitor", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
