//! Storage: volumes, drive health and read/write activity.

use eframe::egui::{self, RichText, Ui};

use super::Ctx;
use crate::level::{self, Level};
use crate::state::History;
use crate::theme::*;
use crate::widgets::*;

#[derive(Default)]
pub struct StorageState {
    pub window: usize,
    /// advanced: also list the virtual mounts (they have no capacity and are hidden by default)
    pub pseudo: bool,
}

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut StorageState) {
    let (s, level) = (c.snap, c.level);
    if st.window == 0 {
        st.window = 120;
    }
    about(
        ui,
        level,
        "Your drives",
        "This is where all your files live. Two things matter: is there enough free space, and is the drive healthy? A nearly full drive makes the computer slow. 'Reading' and 'writing' show how busy the drive is right now.",
        "Each volume shows used and free space. Health comes from S.M.A.R.T., a self-test built into the drive. Read/write rates are the bytes per second apps are moving to and from the drive.",
        "Volumes from statfs via sysinfo (subvolumes of one btrfs filesystem share their free space). Health = S.M.A.R.T. when it can be read. I/O is the sum of the per-process disk counters, so it reflects app activity, not raw device throughput. Wear and temperature need smartmontools.",
    );
    ui.add_space(8.0);

    // Drive health
    card(ui, |ui| {
        title(ui, level.pick("Is my drive healthy?", "Drive health", "Drive health (S.M.A.R.T.)"));
        if let Some(d) = c.slow.drives.first() {
            let ok = d.smart.eq_ignore_ascii_case("verified");
            let unknown = d.smart.is_empty() || d.smart.to_lowercase().contains("not supported");
            let (word, col) = if ok { ("Healthy", c_good()) } else if unknown { ("Not reported", c_dim()) } else { ("Problem reported", c_bad()) };
            ui.horizontal(|ui| {
                ui.label(RichText::new(word).size(24.0).strong().color(col));
                if !d.media_name.is_empty() {
                    dim(ui, &d.media_name);
                }
            });
            ui.add(egui::Label::new(level.pick(
                if ok { "The system ran the drive's built-in self-check and it passed. No action needed." } else if unknown { "The system cannot read this drive's health report. That is normal for some drives and does not mean it is broken." } else { "The system says this drive may fail soon. Back up your files right away." },
                if ok { "S.M.A.R.T. status is 'Verified': the drive reports no failing attributes." } else if unknown { "S.M.A.R.T. is not available through the system for this drive (common for external drives and for reading it without administrator rights)." } else { "S.M.A.R.T. reports a failing attribute. Back up and plan a replacement." },
                &format!("S.M.A.R.T. status = \"{}\". A pass only means no threshold has been crossed; it does not expose wear (percentage used) or media errors.", d.smart),
            )).wrap());
            if level != Level::Beginner {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    kv(ui, "Type", &match d.solid_state { Some(true) => "SSD".to_string(), Some(false) => "Hard disk".to_string(), None => "Unknown".to_string() });
                    kv(ui, "Connection", &if d.protocol.is_empty() { "n/a".to_string() } else { d.protocol.clone() });
                    kv(ui, "Size", &level::bytes(d.size));
                    if level == Level::Advanced {
                        kv(ui, "Device", &d.device);
                        kv(ui, "Internal", match d.internal { Some(true) => "yes", Some(false) => "no", None => "unknown" });
                    }
                });
            }
        } else {
            dim(ui, if c.slow.ready { "Could not read drive health." } else { "Checking the drive..." });
        }
        if level == Level::Advanced {
            ui.add_space(4.0);
            dim(ui, "For wear level, power-on hours and temperature install smartmontools (for example `sudo dnf install smartmontools`) and run `sudo smartctl -a /dev/nvme0n1` (use your drive's device name).");
        }
    });
    ui.add_space(10.0);

    // Volumes
    // beginner: the person's own drives; technical: and the system's own (boot, EFI); advanced: the table below lists everything that has a capacity
    let vols = nemo_monitor_core::volumes::visible(&s.disks, level == Level::Intermediate, false);
    for d in vols.iter().filter(|_| level != Level::Advanced) {
        let used = d.total.saturating_sub(d.avail);
        let pct = used as f32 * 100.0 / d.total.max(1) as f32;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if level == Level::Beginner { nemo_monitor_core::volumes::friendly_name(d) } else if d.name.is_empty() { d.mount.clone() } else { d.name.clone() }).size(17.0).strong());
                if level != Level::Beginner {
                    pill(ui, &d.fs, c_cyan());
                    pill(ui, &d.kind, c_violet());
                    if d.removable {
                        pill(ui, "Removable", c_warn());
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{:.0}% full", pct)).strong().color(load_color(pct, 82.0, 92.0)));
                });
            });
            bar(ui, pct / 100.0, load_color(pct, 82.0, 92.0), 12.0);
            ui.horizontal_wrapped(|ui| {
                if level == Level::Beginner {
                    ui.label(format!("{} free out of {}.", level::bytes_words(d.avail), level::bytes_words(d.total)));
                } else {
                    kv(ui, "Used", &level::bytes(used));
                    kv(ui, "Free", &level::bytes(d.avail));
                    kv(ui, "Total", &level::bytes(d.total));
                    kv(ui, "Mounted at", &d.mount);
                }
            });
        });
        ui.add_space(8.0);
    }

    // Activity
    card(ui, |ui| {
        title(ui, level.pick("How busy is the drive?", "Read / write activity", "Disk I/O (sum of process counters)"));
        ui.horizontal(|ui| {
            stat(ui, level.pick("Opening files", "Reading", "Read"), &level::rate(s.disk_read_bps), c_cyan());
            ui.add_space(30.0);
            stat(ui, level.pick("Saving files", "Writing", "Write"), &level::rate(s.disk_write_bps), c_good());
            if level != Level::Beginner {
                ui.add_space(30.0);
                stat(ui, "Total since Nemo Monitor started", &format!("R {} / W {}", level::bytes(s.disk_read_since_start), level::bytes(s.disk_write_since_start)), c_text());
            }
        });
        ui.add_space(6.0);
        let max = History::max_of(&c.hist.disk_r, 1_000_000.0).max(History::max_of(&c.hist.disk_w, 1_000_000.0));
        line_chart(ui, &[Series { data: &c.hist.disk_r, color: c_cyan(), name: "Read" }, Series { data: &c.hist.disk_w, color: c_good(), name: "Write" }], max * 1.1, 160.0, st.window, &|v| level::rate(v as u64));
        ui.add_space(6.0);
        small_caps(ui, level.pick("Busiest apps right now", "Top disk users", "Top processes by I/O"));
        let mut v: Vec<_> = s.procs.iter().filter(|p| p.read_bps + p.write_bps > 0).collect();
        v.sort_by_key(|p| std::cmp::Reverse(p.read_bps + p.write_bps));
        if v.is_empty() {
            dim(ui, "Nothing is moving much data right now.");
        }
        for p in v.iter().take(5) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("read {} · write {}", level::rate(p.read_bps), level::rate(p.write_bps)));
                });
            });
        }
    });
    if level == Level::Advanced {
        ui.add_space(S3);
        storage_advanced(ui, c, st);
    }
}

// ============================================================ ADVANCED extras

use crate::icons::Icon;

fn storage_advanced(ui: &mut Ui, c: &Ctx, st: &mut StorageState) {
    let s = c.snap;
    card(ui, |ui| {
        section(ui, Icon::Storage, "Volumes");
        if toggle(ui, &crate::i18n::tr("Also show virtual mounts"), st.pseudo).clicked() {
            st.pseudo = !st.pseudo;
        }
        egui::Grid::new("vol_table").num_columns(9).spacing([S4, 5.0]).show(ui, |ui| {
            for h in ["Volume", "Mount", "FS", "Kind", "Total", "Used", "Free", "Used %", "Removable"] {
                ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
            }
            ui.end_row();
            for d in nemo_monitor_core::volumes::visible(&s.disks, true, st.pseudo) {
                let used = d.total.saturating_sub(d.avail);
                let pct = used as f32 * 100.0 / d.total.max(1) as f32;
                ui.label(RichText::new(if d.name.is_empty() { "-" } else { &d.name }).strong());
                ui.label(mono(&d.mount));
                ui.label(mono(&d.fs));
                ui.label(mono(&d.kind));
                ui.label(mono(level::bytes(d.total)));
                ui.label(mono(level::bytes(used)));
                ui.label(mono(level::bytes(d.avail)));
                ui.label(mono(format!("{:.1}%", pct)).color(load_color(pct, 82.0, 92.0)));
                ui.label(mono(if d.removable { "yes" } else { "no" }));
                ui.end_row();
            }
        });
        dim(ui, "Subvolumes of one btrfs filesystem share a single pool of free space; snapshots hold the old data of deleted files until they are removed.");
    });
    ui.add_space(S3);
    card(ui, |ui| {
        section(ui, Icon::Performance, "Throughput statistics");
        columns(ui, 2, |cols| {
            cols[0].label(RichText::new(crate::i18n::tr("Read")).strong());
            stats_row(&mut cols[0], &c.hist.disk_r, st.window, &|v| level::rate(v as u64));
            cols[1].label(RichText::new(crate::i18n::tr("Write")).strong());
            stats_row(&mut cols[1], &c.hist.disk_w, st.window, &|v| level::rate(v as u64));
        });
        dim(ui, "Counters are summed from the per-process disk counters each second; they include page-cache traffic and exclude kernel-internal I/O (file system metadata, swap).");
    });
    ui.add_space(S3);
    columns(ui, 2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Processes, "Busiest right now");
            let mut v: Vec<_> = s.procs.iter().filter(|p| p.read_bps + p.write_bps > 0).collect();
            v.sort_by_key(|p| std::cmp::Reverse(p.read_bps + p.write_bps));
            egui::Grid::new("io_now").num_columns(4).spacing([S4, 4.0]).show(ui, |ui| {
                for h in ["Process", "PID", "Read/s", "Write/s"] {
                    ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
                }
                ui.end_row();
                for p in v.iter().take(10) {
                    ui.label(RichText::new(&p.name).strong());
                    ui.label(mono(p.pid.to_string()));
                    ui.label(mono(level::bytes(p.read_bps)));
                    ui.label(mono(level::bytes(p.write_bps)));
                    ui.end_row();
                }
            });
            if v.is_empty() {
                dim(ui, "Nothing is moving data at the moment.");
            }
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Storage, "Lifetime writers (SSD wear insight)");
            let mut v: Vec<_> = s.procs.iter().collect();
            v.sort_by_key(|p| std::cmp::Reverse(p.total_written));
            egui::Grid::new("io_life").num_columns(4).spacing([S4, 4.0]).show(ui, |ui| {
                for h in ["Process", "PID", "Written", "Read"] {
                    ui.label(RichText::new(h).size(11.0).color(c_dim()).strong());
                }
                ui.end_row();
                for p in v.iter().take(10) {
                    ui.label(RichText::new(&p.name).strong());
                    ui.label(mono(p.pid.to_string()));
                    ui.label(mono(level::bytes(p.total_written)));
                    ui.label(mono(level::bytes(p.total_read)));
                    ui.end_row();
                }
            });
            dim(ui, "Bytes since each process started. Long-lived heavy writers matter most for SSD endurance.");
        });
    });
}
