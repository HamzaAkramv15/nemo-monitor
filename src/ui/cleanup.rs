//! Cleanup: largest files, folders, caches, old files and exact duplicates, with safe
//! "Move to Trash" actions (never permanent deletion).
//!
//! Beginner:  "Space savers" cards in plain words, one safe action at a time.
//! Technical: sortable, filterable tables with multi-select.
//! Advanced:  adds scan options, a size-by-type breakdown, full paths, fingerprints, CSV export.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, vec2, Align2, Color32, RichText, Ui};

use super::Ctx;
use crate::cleanup::{self, CacheAction, DupGroup, FileEntry, FileKind, ScanOptions, ScanRef, ScanState};
use crate::icons::Icon;
use crate::level::{self, Level};
use crate::table::{self, Cell, Col, Row};
use crate::theme::*;
use crate::widgets::*;

struct Pending {
    title: String,
    /// (path, move only the contents)
    items: Vec<(PathBuf, bool)>,
    bytes: u64,
}

pub struct CleanupState {
    scan: ScanRef,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    min_mb: f32,
    dup_mb: f32,
    hidden: bool,
    view: usize,
    sort: (usize, bool),
    kind: Option<FileKind>,
    search: String,
    sel: HashSet<PathBuf>,
    confirm: Option<Pending>,
    msg: Option<(String, Instant, bool)>,
    dup_limit: usize,
    started: bool,
}

impl Default for CleanupState {
    fn default() -> Self {
        CleanupState {
            scan: Arc::new(Mutex::new(ScanState::default())),
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            min_mb: 50.0,
            dup_mb: 5.0,
            hidden: false,
            view: 0,
            sort: (3, true),
            kind: None,
            search: String::new(),
            sel: HashSet::new(),
            confirm: None,
            msg: None,
            dup_limit: 25,
            started: false,
        }
    }
}

impl CleanupState {
    /// (files scanned, bytes scanned, reclaimable bytes) for reports, once a scan has finished.
    pub fn summary(&self) -> Option<(u64, u64, u64)> {
        let s = self.scan.lock().ok()?;
        if !s.done {
            return None;
        }
        let caches: u64 = s.caches.iter().filter(|c| c.safe).map(|c| c.size).sum();
        let dups: u64 = s.dups.iter().map(|g| g.wasted()).sum();
        Some((s.files_seen, s.bytes_seen, caches + dups))
    }
}

// ------------------------------------------------------------------ helpers

fn civil(days: i64) -> (i64, u32, u32) {
    // days since 1970-01-01 -> y-m-d (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn ymd(epoch: u64) -> String {
    let (y, m, d) = civil((epoch / 86400) as i64);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn age(epoch: u64) -> String {
    let now = crate::history::epoch_now();
    let d = now.saturating_sub(epoch) / 86400;
    match d {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=29 => format!("{} days ago", d),
        30..=364 => format!("{} months ago", d / 30),
        _ => format!("{:.1} years ago", d as f32 / 365.0),
    }
}

fn short_path(p: &str) -> String {
    let h = cleanup::home().to_string_lossy().into_owned();
    match p.strip_prefix(&h) {
        Some(r) => format!("~{}", r),
        None => p.to_string(),
    }
}

fn kind_color(k: FileKind) -> Color32 {
    match k {
        FileKind::Video => c_violet(),
        FileKind::Image => c_info(),
        FileKind::Audio => c_good(),
        FileKind::Archive => c_warn(),
        FileKind::DiskImage => c_bad(),
        FileKind::Document => c_accent(),
        FileKind::Code => c_faint(),
        FileKind::Installer => c_warn(),
        FileKind::Package => c_violet(),
        FileKind::Other => c_dim(),
    }
}

fn toast(st: &mut CleanupState, m: impl Into<String>, ok: bool) {
    st.msg = Some((m.into(), Instant::now(), ok));
}

// ------------------------------------------------------------------ main

pub fn show(ui: &mut Ui, c: &Ctx, st: &mut CleanupState) {
    let level = c.level;
    about(
        ui,
        level,
        "How Cleanup works",
        "Cleanup looks through your own files (your home folder) for the biggest items, copies of the same file, and temporary files apps no longer need. It only reads file names and sizes. Nothing is ever deleted: things you choose go to the Trash, where you can still get them back.",
        "Nemo Monitor walks your home folder (skipping Library, hidden folders and app internals), lists large files and folders, finds exact duplicates by size and content fingerprint, and sizes known caches. Selected items are moved to the Trash with a confirmation; nothing is deleted permanently.",
        "Scan = iterative directory walk (symlinks not followed, packages treated as single items). Duplicates: group by size, then partial hash (head+tail 64 KiB), then full 128-bit content hash; hard links (same dev/inode) are excluded. Removal = rename(2) into ~/.Trash with collision-safe names, restricted to paths under $HOME and never to standard folders or app bundles.",
    );
    ui.add_space(S2);

    if !st.started && std::env::var("TASKLENS_AUTOSCAN").is_ok() {
        start_scan(st);
    }
    // ---------------- scan header
    let (running, done) = {
        let s = st.scan.lock().unwrap();
        (s.running, s.done)
    };
    card(ui, |ui| {
        if !running && !done {
            {
                ui.vertical(|ui| {
                    ui.label(RichText::new(level.pick("Find what is taking up space", "Scan your files", "Scan $HOME")).size(18.0).strong());
                    ui.add(egui::Label::new(RichText::new(level.pick(
                        "Nemo Monitor will look through your files (this can take a minute or two). It only reads names and sizes, and nothing is deleted unless you choose it.",
                        "Reads file names, sizes and dates under your home folder. Contents are only read to compare possible duplicates.",
                        "Walks $HOME excluding the trash, .git and dot-folders (toggle below). File contents are read only for duplicate candidates (head and tail first, then the whole file).",
                    )).color(c_dim())).wrap());
                });
                // the button goes under the text, never over it
                ui.add_space(S2);
                if primary(ui, level.pick("Scan my files", "Start scan", "Start scan")).clicked() {
                    start_scan(st);
                }
            }
        } else if running {
            let s = st.scan.lock().unwrap();
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(20.0));
                ui.vertical(|ui| {
                    ui.label(RichText::new(&s.stage).size(16.0).strong());
                    ui.label(RichText::new(format!("{} files · {} · {:.0}s", s.files_seen, level::bytes(s.bytes_seen), s.elapsed)).color(c_dim()));
                    ui.label(RichText::new(short_path(&s.current)).size(12.0).color(c_faint()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "Stop").clicked() {
                        st.cancel.store(true, Ordering::Relaxed);
                    }
                });
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        } else {
            let (files_seen, bytes_seen, reclaim, elapsed, skipped) = {
                let s = st.scan.lock().unwrap();
                let reclaim: u64 = s.caches.iter().filter(|c| c.safe).map(|c| c.size).sum::<u64>() + s.dups.iter().map(|g| g.wasted()).sum::<u64>();
                (s.files_seen, s.bytes_seen, reclaim, s.elapsed, s.skipped)
            };
            let mut again = false;
            ui.horizontal(|ui| {
                stat(ui, level.pick("Files looked at", "Files scanned", "Files scanned"), &files_seen.to_string(), c_text());
                ui.add_space(S5);
                stat(ui, level.pick("Total size", "Total size", "Total bytes"), &level::bytes(bytes_seen), c_text());
                ui.add_space(S5);
                stat(ui, level.pick("You could free up", "Reclaimable", "Reclaimable (safe caches + duplicates)"), &level::bytes(reclaim), c_good());
                if level == Level::Advanced {
                    ui.add_space(S5);
                    stat(ui, "Scan time", &format!("{:.1}s{}", elapsed, if skipped > 0 { format!(" · {} folders unreadable", skipped) } else { String::new() }), c_text());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "Scan again").clicked() {
                        again = true;
                    }
                });
            });
            if again {
                start_scan(st);
            }
        }
        if level == Level::Advanced && !running {
            ui.add_space(S2);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr("List files over")).color(c_dim()));
                ui.add(egui::DragValue::new(&mut st.min_mb).range(1.0..=5000.0).speed(5.0).suffix(" MB"));
                ui.label(RichText::new(crate::i18n::tr("Duplicates over")).color(c_dim()));
                ui.add(egui::DragValue::new(&mut st.dup_mb).range(0.1..=5000.0).speed(1.0).suffix(" MB"));
                ui.checkbox(&mut st.hidden, crate::i18n::tr("Include hidden folders"));
                dim(ui, "(applies to the next scan)");
            });
        }
    });
    if let Some((m, t, ok)) = &st.msg {
        if t.elapsed().as_secs() < 8 {
            ui.add_space(S1);
            ui.label(RichText::new(m).color(if *ok { c_good() } else { c_bad() }));
        }
    }
    if !done {
        confirm_dialog(ui.ctx(), st);
        return;
    }
    ui.add_space(S2);

    // ---------------- views
    let labels: Vec<&str> = if level == Level::Beginner { vec!["Space savers", "Biggest files", "Duplicates"] } else { vec!["Overview", "Largest files", "Folders", "Duplicates", "Caches", "Old files"] };
    st.view = st.view.min(labels.len() - 1);
    if let Some(i) = chips(ui, &labels, st.view, c_accent()) {
        st.view = i;
        st.sel.clear();
        st.dup_limit = 25;
    }
    ui.add_space(S2);
    let name = labels[st.view];

    let scan = st.scan.clone();
    let s = scan.lock().unwrap();
    let mut actions: Vec<Pending> = Vec::new();
    match name {
        "Space savers" | "Overview" => overview(ui, level, st, &s, &mut actions),
        "Biggest files" | "Largest files" => files_table(ui, level, st, &s, false, &mut actions),
        "Old files" => files_table(ui, level, st, &s, true, &mut actions),
        "Folders" => folders_view(ui, level, &s),
        "Duplicates" => dups_view(ui, level, st, &s, &mut actions),
        _ => caches_view(ui, level, st, &s, &mut actions),
    }
    drop(s);
    if let Some(p) = actions.pop() {
        st.confirm = Some(p);
    }
    selection_bar(ui, level, st);
    confirm_dialog(ui.ctx(), st);
}

fn start_scan(st: &mut CleanupState) {
    st.sel.clear();
    st.started = true;
    let opts = ScanOptions { min_size: (st.min_mb * 1_048_576.0) as u64, dup_min: (st.dup_mb * 1_048_576.0) as u64, include_hidden: st.hidden };
    cleanup::start(&st.scan, opts, st.cancel.clone());
}

// ------------------------------------------------------------------ overview

fn overview(ui: &mut Ui, level: Level, st: &mut CleanupState, s: &ScanState, actions: &mut Vec<Pending>) {
    let safe: Vec<&cleanup::CacheItem> = s.caches.iter().filter(|c| c.safe && c.action != CacheAction::InfoOnly).collect();
    let safe_total: u64 = safe.iter().map(|c| c.size).sum();
    let dup_total: u64 = s.dups.iter().map(|g| g.wasted()).sum();
    let big: Vec<&FileEntry> = s.files.iter().filter(|f| f.kind != FileKind::Package).take(5).collect();
    columns(ui, 2, |cols| {
        card(&mut cols[0], |ui| {
            section(ui, Icon::Cleanup, level.pick("Safe to clear", "Caches and temporary files", "Known caches (safe)"));
            ui.label(RichText::new(level::bytes(safe_total)).size(30.0).strong().color(c_good()));
            ui.add(egui::Label::new(RichText::new(level.pick(
                "Temporary files that apps rebuild by themselves. Clearing them frees space without losing anything you made.",
                "Regenerable caches and logs. The next launch of an app may be a little slower.",
                "Items classed 'safe': caches under ~/.cache, thumbnails, package-manager downloads and similar files that are made again when needed.",
            )).color(c_dim())).wrap());
            ui.add_space(S1);
            for c in safe.iter().take(4) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&c.label).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(mono(level::bytes(c.size))));
                });
            }
            ui.add_space(S2);
            ui.horizontal(|ui| {
                if !safe.is_empty() && primary(ui, "Clear all safe items...").clicked() {
                    actions.push(Pending { title: "Clear caches and temporary files".into(), items: safe.iter().map(|c| (c.path.clone(), c.action == CacheAction::ContentsToTrash)).collect(), bytes: safe_total });
                }
                if level != Level::Beginner && btn(ui, "Review").clicked() {
                    st.view = 4;
                }
            });
        });
        card(&mut cols[1], |ui| {
            section(ui, Icon::Storage, level.pick("Duplicate files", "Duplicates", "Exact duplicates"));
            ui.label(RichText::new(level::bytes(dup_total)).size(30.0).strong().color(if dup_total > 0 { c_warn() } else { c_dim() }));
            ui.add(egui::Label::new(RichText::new(if s.dups.is_empty() {
                "No exact duplicates found among the files over the size limit.".to_string()
            } else {
                level.pick(
                    &format!("{} sets of identical files. Keeping one copy of each and moving the rest to the Trash would free this space.", s.dups.len()),
                    &format!("{} duplicate sets; the extra copies waste this much space.", s.dups.len()),
                    &format!("{} groups with identical size and 128-bit content hash (hard links excluded).", s.dups.len()),
                ).to_string()
            }).color(c_dim())).wrap());
            ui.add_space(S2);
            if !s.dups.is_empty() && btn(ui, "Review duplicates").clicked() {
                st.view = if level == Level::Beginner { 2 } else { 3 };
                st.dup_limit = 25;
            }
        });
    });
    ui.add_space(S2);
    card(ui, |ui| {
        section(ui, Icon::Processes, level.pick("The biggest files", "Largest files", "Largest files"));
        if big.is_empty() {
            dim(ui, "No large files found.");
        }
        for f in &big {
            ui.horizontal(|ui| {
                pill(ui, f.kind.label(), kind_color(f.kind));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(mono(level::bytes(f.size)));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(f.name()).strong()).truncate());
                    });
                });
            });
        }
        ui.add_space(S1);
        if btn(ui, "See all large files").clicked() {
            st.view = 1;
        }
    });
    if level != Level::Beginner {
        ui.add_space(S2);
        breakdown(ui, level, s);
    }
}

/// Size by file type: stacked bar plus legend.
fn breakdown(ui: &mut Ui, level: Level, s: &ScanState) {
    let mut by: Vec<(FileKind, u64, usize)> = FileKind::ALL.iter().map(|k| (*k, 0u64, 0usize)).collect();
    for f in &s.files {
        if let Some(e) = by.iter_mut().find(|e| e.0 == f.kind) {
            e.1 += f.size;
            e.2 += 1;
        }
    }
    let total: u64 = by.iter().map(|e| e.1).sum::<u64>().max(1);
    by.sort_by_key(|e| std::cmp::Reverse(e.1));
    card(ui, |ui| {
        section(ui, Icon::Storage, "Large files by type");
        let segs: Vec<(f32, Color32)> = by.iter().map(|e| (e.1 as f32 / total as f32, kind_color(e.0))).collect();
        stacked_bar(ui, &segs, 22.0);
        ui.add_space(S1);
        ui.horizontal_wrapped(|ui| {
            for (k, sz, n) in by.iter().filter(|e| e.1 > 0) {
                legend_dot(ui, kind_color(*k), &if level == Level::Advanced { format!("{} {} ({} files)", k.label(), level::bytes(*sz), n) } else { format!("{} {}", k.label(), level::bytes(*sz)) });
            }
        });
    });
}

// ------------------------------------------------------------------ files table

fn files_table(ui: &mut Ui, level: Level, st: &mut CleanupState, s: &ScanState, old_only: bool, actions: &mut Vec<Pending>) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.search).hint_text(crate::i18n::tr("Search name or folder")).desired_width(220.0));
        if level != Level::Beginner {
            let kinds: Vec<&str> = std::iter::once("All types").chain(FileKind::ALL.iter().map(|k| k.label())).collect();
            let cur = st.kind.map(|k| FileKind::ALL.iter().position(|x| *x == k).unwrap() + 1).unwrap_or(0);
            if let Some(i) = chips(ui, &kinds, cur, c_info()) {
                st.kind = if i == 0 { None } else { Some(FileKind::ALL[i - 1]) };
            }
        }
    });
    let q = st.search.to_lowercase();
    let now = crate::history::epoch_now();
    let mut list: Vec<&FileEntry> = s
        .files
        .iter()
        .filter(|f| st.kind.map(|k| f.kind == k).unwrap_or(true))
        .filter(|f| !old_only || now.saturating_sub(f.modified) > 365 * 86400)
        .filter(|f| q.is_empty() || f.name().to_lowercase().contains(&q) || f.folder().to_lowercase().contains(&q))
        .collect();
    let (col, desc) = st.sort;
    list.sort_by(|a, b| {
        let o = match col {
            0 => a.name().to_lowercase().cmp(&b.name().to_lowercase()),
            1 => a.folder().cmp(&b.folder()),
            2 => (a.kind as u8).cmp(&(b.kind as u8)),
            4 => a.modified.cmp(&b.modified),
            _ => a.size.cmp(&b.size),
        };
        if desc { o.reverse() } else { o }
    });
    let total: u64 = list.iter().map(|f| f.size).sum();
    dim(ui, format!("{} files · {}{}", list.len(), level::bytes(total), if old_only { " · not changed for over a year" } else { "" }));
    let cols = match level {
        Level::Beginner => vec![
            Col { title: "Name", width: 0.0, right: false, help: "File name." },
            Col { title: "Where", width: 0.0, right: false, help: "Folder it lives in." },
            Col { title: "Kind", width: 110.0, right: false, help: "What sort of file it is." },
            Col { title: "Size", width: 100.0, right: true, help: "How much space it takes." },
            Col { title: "Last changed", width: 120.0, right: false, help: "When it was last modified." },
        ],
        _ => vec![
            Col { title: "Name", width: 0.0, right: false, help: "File name." },
            Col { title: if level == Level::Advanced { "Path" } else { "Folder" }, width: 0.0, right: false, help: "Containing folder." },
            Col { title: "Type", width: 110.0, right: false, help: "Detected from the extension." },
            Col { title: "Size", width: 96.0, right: true, help: "Size on disk." },
            Col { title: "Modified", width: if level == Level::Advanced { 150.0 } else { 120.0 }, right: false, help: "Last modified." },
        ],
    };
    let rows: Vec<Row> = list
        .iter()
        .take(3000)
        .enumerate()
        .map(|(i, f)| Row {
            check: Some(st.sel.contains(&f.path)),
            id: i as u64,
            cells: vec![
                Cell::T(f.name()),
                Cell::C(if level == Level::Advanced { f.folder() } else { short_path(&f.folder()) }, c_dim()),
                Cell::C(f.kind.label().to_string(), kind_color(f.kind)),
                Cell::T(if level == Level::Advanced { format!("{} ({})", level::bytes(f.size), f.size) } else { level::bytes(f.size) }),
                Cell::C(if level == Level::Advanced { format!("{}  {}", ymd(f.modified), age(f.modified)) } else { age(f.modified) }, c_dim()),
            ],
        })
        .collect();
    let avail = ui.available_height();
    let out = table::table(ui, &cols, &rows, None, (col, desc), (avail - 70.0).clamp(240.0, 640.0));
    if let Some(cx) = out.sort_col {
        if st.sort.0 == cx { st.sort.1 = !st.sort.1 } else { st.sort = (cx, cx != 0 && cx != 1 && cx != 2) }
    }
    if let Some(i) = out.toggled.or(out.clicked) {
        if let Some(f) = list.get(i as usize) {
            if !st.sel.remove(&f.path) {
                st.sel.insert(f.path.clone());
            }
        }
    }
    let _ = actions;
}

// ------------------------------------------------------------------ folders

fn folders_view(ui: &mut Ui, level: Level, s: &ScanState) {
    dim(ui, "The biggest folders (up to four levels deep). Open one in your file manager to decide what to do with it - whole folders are never moved from here.");
    let total = s.bytes_seen.max(1);
    let cols = [
        Col { title: "Folder", width: 0.0, right: false, help: "Folder path." },
        Col { title: "Size", width: 100.0, right: true, help: "Total size of everything inside." },
        Col { title: "Share", width: 180.0, right: false, help: "Share of everything scanned." },
    ];
    let rows: Vec<Row> = s
        .folders
        .iter()
        .take(400)
        .enumerate()
        .map(|(i, (p, sz))| Row {
            check: None,
            id: i as u64,
            cells: vec![Cell::T(if level == Level::Advanced { p.to_string_lossy().into_owned() } else { short_path(&p.to_string_lossy()) }), Cell::T(level::bytes(*sz)), Cell::Bar(*sz as f32 / total as f32 * 2.0, c_accent(), format!("{:.1}%", *sz as f32 * 100.0 / total as f32))],
        })
        .collect();
    let out = table::table(ui, &cols, &rows, None, (1, true), 420.0);
    if let Some(i) = out.clicked {
        if let Some((p, _)) = s.folders.get(i as usize) {
            cleanup::reveal(p);
        }
    }
    dim(ui, "Click a row to reveal that folder in your file manager.");
}

// ------------------------------------------------------------------ caches

fn caches_view(ui: &mut Ui, level: Level, st: &mut CleanupState, s: &ScanState, actions: &mut Vec<Pending>) {
    let cols = [
        Col { title: "Item", width: 0.0, right: false, help: "What it is." },
        Col { title: "Safety", width: 130.0, right: false, help: "Safe = regenerated automatically. Review = check first." },
        Col { title: "Size", width: 96.0, right: true, help: "Space used." },
        Col { title: "Why it is here", width: 0.0, right: false, help: "" },
    ];
    let rows: Vec<Row> = s
        .caches
        .iter()
        .enumerate()
        .map(|(i, c)| Row {
            check: if c.action == CacheAction::InfoOnly { None } else { Some(st.sel.contains(&c.path)) },
            id: i as u64,
            cells: vec![Cell::T(c.label.clone()), Cell::C(if c.safe { "Safe to clear".into() } else if c.action == CacheAction::InfoOnly { "Info".into() } else { "Review first".into() }, if c.safe { c_good() } else { c_warn() }), Cell::T(level::bytes(c.size)), Cell::C(if level == Level::Advanced { format!("{}  ({})", c.note, c.path.display()) } else { c.note.clone() }, c_dim())],
        })
        .collect();
    let out = table::table(ui, &cols, &rows, None, (2, true), 380.0);
    if let Some(i) = out.toggled.or(out.clicked) {
        if let Some(c) = s.caches.get(i as usize) {
            if c.action != CacheAction::InfoOnly && !st.sel.remove(&c.path) {
                st.sel.insert(c.path.clone());
            }
        }
    }
    ui.add_space(S1);
    let chosen: Vec<&cleanup::CacheItem> = s.caches.iter().filter(|c| st.sel.contains(&c.path)).collect();
    if !chosen.is_empty() {
        let bytes: u64 = chosen.iter().map(|c| c.size).sum();
        if primary(ui, format!("Move {} item(s) to the Trash ({})", chosen.len(), level::bytes(bytes))).clicked() {
            actions.push(Pending { title: "Clear selected caches".into(), items: chosen.iter().map(|c| (c.path.clone(), c.action == CacheAction::ContentsToTrash)).collect(), bytes });
        }
    }
}

// ------------------------------------------------------------------ duplicates

fn dups_view(ui: &mut Ui, level: Level, st: &mut CleanupState, s: &ScanState, actions: &mut Vec<Pending>) {
    let _ = actions;
    if s.dups.is_empty() {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                status_icon(ui, crate::diagnostics::Sev::Good, 22.0);
                ui.label(RichText::new(crate::i18n::tr("No exact duplicates found.")).size(16.0));
            });
            dim(ui, format!("Only files larger than the minimum size are compared ({}).", level::bytes((st.dup_mb * 1_048_576.0) as u64)));
        });
        return;
    }
    let wasted: u64 = s.dups.iter().map(|g| g.wasted()).sum();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} sets · {} wasted", s.dups.len(), level::bytes(wasted))).size(16.0).strong());
        if btn(ui, "Select extras in all sets (keep oldest)").clicked() {
            for g in &s.dups {
                select_extras(st, g, true);
            }
        }
    });
    ui.add_space(S1);
    let shown = st.dup_limit.min(s.dups.len());
    egui::ScrollArea::vertical().id_salt("dups_scroll").max_height(560.0).auto_shrink([false, false]).show(ui, |ui| {
        for (gi, g) in s.dups.iter().take(shown).enumerate() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(g.files[0].name()).size(15.0).strong());
                    pill(ui, &format!("{} copies", g.files.len()), c_warn());
                    dim(ui, format!("{} each · {} reclaimable", level::bytes(g.size), level::bytes(g.wasted())));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_btn(ui, "Keep newest").clicked() {
                            select_extras(st, g, false);
                        }
                        if small_btn(ui, "Keep oldest").clicked() {
                            select_extras(st, g, true);
                        }
                    });
                });
                for f in &g.files {
                    ui.horizontal(|ui| {
                        let mut on = st.sel.contains(&f.path);
                        if ui.checkbox(&mut on, crate::i18n::tr("")).changed() {
                            if on { st.sel.insert(f.path.clone()); } else { st.sel.remove(&f.path); }
                        }
                        ui.add(egui::Label::new(RichText::new(short_path(&f.folder())).color(c_dim())).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_btn(ui, "Reveal").clicked() {
                                cleanup::reveal(&f.path);
                            }
                            ui.label(RichText::new(age(f.modified)).color(c_dim()).size(12.5));
                        });
                    });
                }
                if level == Level::Advanced {
                    ui.label(mono(format!("fingerprint {}  ·  group {}", &g.fingerprint[..16.min(g.fingerprint.len())], gi + 1)).color(c_faint()));
                }
            });
            ui.add_space(S1);
        }
        if shown < s.dups.len() && btn(ui, format!("Show more ({} more sets)", s.dups.len() - shown)).clicked() {
            st.dup_limit += 25;
        }
    });
}

fn select_extras(st: &mut CleanupState, g: &DupGroup, keep_oldest: bool) {
    // files are sorted oldest first
    let keep = if keep_oldest { 0 } else { g.files.len() - 1 };
    for (i, f) in g.files.iter().enumerate() {
        if i == keep {
            st.sel.remove(&f.path);
        } else {
            st.sel.insert(f.path.clone());
        }
    }
}

// ------------------------------------------------------------------ selection + confirm

fn selection_bar(ui: &mut Ui, level: Level, st: &mut CleanupState) {
    if st.sel.is_empty() {
        return;
    }
    let (bytes, n_files) = {
        let s = st.scan.lock().unwrap();
        let mut b = 0u64;
        for f in &s.files {
            if st.sel.contains(&f.path) {
                b += f.size;
            }
        }
        for g in &s.dups {
            for f in &g.files {
                if st.sel.contains(&f.path) && !s.files.iter().any(|x| x.path == f.path) {
                    b += f.size;
                }
            }
        }
        for cch in &s.caches {
            if st.sel.contains(&cch.path) {
                b += cch.size;
            }
        }
        (b, st.sel.len())
    };
    ui.add_space(S2);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} selected", n_files)).strong());
            dim(ui, level::bytes(bytes));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if danger(ui, "Move to Trash...").clicked() {
                    let items: Vec<(PathBuf, bool)> = {
                        let s = st.scan.lock().unwrap();
                        st.sel.iter().map(|p| (p.clone(), s.caches.iter().any(|c| &c.path == p && c.action == CacheAction::ContentsToTrash))).collect()
                    };
                    st.confirm = Some(Pending { title: "Move selected items to the Trash".into(), items, bytes });
                }
                if btn(ui, "Clear selection").clicked() {
                    st.sel.clear();
                }
                if level == Level::Advanced && btn(ui, "Export list (CSV)").clicked() {
                    let csv: String = st.sel.iter().map(|p| format!("\"{}\"\n", p.display())).collect();
                    let path = format!("{}/Downloads/Nemo Monitor-selection.csv", cleanup::home().display());
                    match std::fs::write(&path, csv) {
                        Ok(_) => toast(st, format!("Saved {}", path), true),
                        Err(e) => toast(st, format!("Could not save: {}", e), false),
                    }
                }
            });
        });
    });
}

fn confirm_dialog(ctx: &egui::Context, st: &mut CleanupState) {
    let Some(p) = st.confirm.as_ref() else { return };
    let (title, n, bytes) = (p.title.clone(), p.items.len(), p.bytes);
    let preview: Vec<String> = p.items.iter().take(6).map(|(x, c)| format!("{}{}", short_path(&x.to_string_lossy()), if *c { "  (contents)" } else { "" })).collect();
    let mut decision = 0; // 1 = go, 2 = cancel
    egui::Window::new(RichText::new(title).strong())
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.add(egui::Label::new(format!("Move {} item(s) ({}) to the Trash?", n, level::bytes(bytes))).wrap());
            ui.add_space(S1);
            for l in &preview {
                ui.label(mono(l.clone()).color(c_dim()));
            }
            if n > preview.len() {
                dim(ui, format!("... and {} more", n - preview.len()));
            }
            ui.add_space(S2);
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Nothing is deleted permanently. You can restore these items from the Trash until you empty it.")).color(c_good())).wrap());
            ui.add_space(S2);
            ui.horizontal(|ui| {
                if btn(ui, "Cancel").clicked() {
                    decision = 2;
                }
                if danger(ui, "Move to Trash").clicked() {
                    decision = 1;
                }
            });
        });
    match decision {
        2 => st.confirm = None,
        1 => {
            let p = st.confirm.take().unwrap();
            let (mut ok, mut failed) = (0usize, Vec::<String>::new());
            let mut removed: Vec<PathBuf> = Vec::new();
            for (path, contents) in &p.items {
                if *contents {
                    if let Ok(rd) = std::fs::read_dir(path) {
                        for e in rd.flatten() {
                            match cleanup::trash(&e.path()) {
                                Ok(_) => ok += 1,
                                Err(e) => failed.push(e),
                            }
                        }
                    }
                    removed.push(path.clone());
                } else {
                    match cleanup::trash(path) {
                        Ok(_) => {
                            ok += 1;
                            removed.push(path.clone());
                        }
                        Err(e) => failed.push(e),
                    }
                }
            }
            {
                let mut s = st.scan.lock().unwrap();
                s.files.retain(|f| !removed.iter().any(|r| f.path.starts_with(r)));
                for g in s.dups.iter_mut() {
                    g.files.retain(|f| !removed.iter().any(|r| f.path.starts_with(r)));
                }
                s.dups.retain(|g| g.files.len() > 1);
                s.caches.retain(|c| !removed.contains(&c.path));
            }
            st.sel.clear();
            if failed.is_empty() {
                toast(st, format!("Moved {} item(s) to the Trash ({}). Restore them from the Trash if needed.", ok, level::bytes(p.bytes)), true);
            } else {
                toast(st, format!("Moved {}; {} could not be moved: {}", ok, failed.len(), failed.first().cloned().unwrap_or_default()), false);
            }
        }
        _ => {}
    }
    let _ = vec2(0.0, 0.0);
}
