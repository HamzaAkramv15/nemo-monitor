pub use nemo_monitor_core::{cleanup, crashes, data, diagnostics, history, knowledge, level, linux, nemo, report, state, why};
mod app;
mod drive;
mod glossary;
mod i18n;
mod i18n_pt_br;
mod i18n_ru;
mod icons;
mod table;
mod theme;
mod ui;
mod widgets;

/// Headless background recorder (`Nemo Monitor --collect`): one tick a minute through the same recorder the window uses, written to the history file.
/// While a window is open (its heartbeat is fresh) it stays quiet, so the same minute is never written twice.
fn collect_forever() -> ! {
    use std::sync::{Arc, Mutex};
    use nemo_monitor_core::{recorder::Recorder, store::Store, metric::{now_ms, Fs}};
    let shared: data::SharedRef = Arc::new(Mutex::new(data::Shared::default()));
    data::spawn(shared.clone(), None);
    let (store, _aside) = Store::open(&nemo_monitor_core::store::default_path(), now_ms() as i64);
    let mut rec = Recorder::new(store, Fs::real());
    let keep = nemo_monitor_core::prefs::load().keep_days;
    rec.keep_days = keep;
    let mut tick = 0u64;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        tick += 1;
        if let Ok(mut g) = shared.lock() {
            if let Some(s) = g.snap.clone() {
                history::append_sample(&history::Sample::from_now(&s, &g.slow));
            }
            if g.usage.dirty {
                g.usage.save();
            }
        }
        if !history::window_open() {
            rec.tick(now_ms());
            if tick % 5 == 0 {
                rec.slow(now_ms(), Some(&nemo_monitor_core::nemo::fetch()), &[]);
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
            .with_inner_size(std::env::var("NEMO_MONITOR_SIZE").ok().and_then(|v| { let (w, h) = v.split_once('x')?; Some([w.parse().ok()?, h.parse().ok()?]) }).unwrap_or([1000.0, 700.0]))
            .with_min_inner_size([560.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("Nemo Monitor", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
