> This is the README as the fork found it (TaskLens, a course project) plus the notes of the fork's first version. It is kept for credit and history; it describes macOS-first behaviour that the Nemo Monitor README no longer claims. Start from the [README](../README.md).

# Nemo Monitor

**A system monitor that explains itself, in the look of the Nemo desktop.** A fork of [TaskLens](https://github.com/ahmedido8090-art/TaskLens) (an Operating Systems course project by Ahmed and friends), reworked for Linux and for Nemo: it reads the palette, the light or dark choice and the corner style from your Nemo style files, uses Noto Sans and the Tiny5 pixel face, and takes its data from `/proc`, `/sys`, `ss`, `lsblk`, `systemctl`, `coredumpctl` and the journal instead of the macOS tools.

**Health** (new page, first in the sidebar after Overview): how the Nemo desktop is doing, as the desktop says it. The monitor does not judge anything itself: it
runs `nemo-shell health --json`, `doctor --json` and `resilience --json` (the schema is in the Nemo repository, `docs/HEALTH-JSON.md`) in a thread and shows
the findings (what, why, what to do, copy the command, hide for a day), the checks of `nemo doctor` as lists, how the shell has been holding up (exits,
panics, safe mode, settings snapshots with a guarded "go back") and a button that makes the problem report. An older Nemo that does not know the JSON is
told apart from a damaged answer; "could not check" is never shown as "fine". The Overview carries the same sentence on top.

What changed from upstream:
- the palette, corners and fonts follow `~/.config/nemo/style.json` (no hard-coded colours)
- Linux readings: memory (`/proc/meminfo`, `/proc/vmstat`), speed cap (cpufreq), battery wear, drive (`lsblk`, SMART when allowed), connections (`ss`), startup (autostart entries and systemd services), crashes (`coredumpctl`, kernel out-of-memory kills), last shutdown (journal)
- Cleanup follows the freedesktop Trash (with `.trashinfo`, so files can be put back) and never offers keys or settings folders
- background recording is a systemd user service
- the wording says "computer", not "Mac"
- macOS code paths are kept as upstream wrote them but are not tested here

Credit and licence: the upstream repository carries no licence file, so the original code stays the property of its authors; this fork is published with their knowledge. The bundled fonts are Noto Sans (SIL OFL, see `assets/OFL-notosans.txt`) and Tiny5 (SIL OFL).

Build: `cargo build --release`, run `target/release/nemo-monitor`. Tests: `cargo test`.

---

Original README of TaskLens follows.

# TaskLens

**A task manager that explains itself.** TaskLens is a native desktop system monitor written in Rust (egui). It shows processes, CPU, memory, storage, network, startup services and crash history, and explains every number at three levels:

| View | For | Shows |
|------|-----|-------|
| **Beginner** | No OS background | Plain words, verdicts and numbered steps to fix problems |
| **Technical** | Students / power users | Real metrics with units, tables and charts |
| **Advanced** | Engineers | Raw counters, statistics, process inspector, the command or call behind each number |

Press **1 / 2 / 3** to switch levels.

> Operating Systems course project (SET213, Dr. Fatma Sakr), Egyptian Chinese University, 2026/2027.

![Diagnostics in Beginner view](docs/images/fig01-diagnostics-beginner.png)

## Project deliverables
- **Demo video:** [docs/TaskLens-Demo.mp4](docs/TaskLens-Demo.mp4)
- **Report:** [docs/TaskLens-Report.pdf](docs/TaskLens-Report.pdf) ([.docx](docs/TaskLens-Report.docx))
- **Presentation:** [docs/TaskLens-Presentation.pptx](docs/TaskLens-Presentation.pptx)

## Features
- **Tabs:** Overview, Processes, Performance, Startup & Services, Storage, Network, Cleanup, History, Diagnostics
- **"Why is my Mac slow?"**: one button that correlates heat, CPU, memory, disk and queueing into a single verdict, with evidence and a list of what was ruled out
- **Cleanup**: largest files, caches, old files and exact duplicates (size → partial hash → full 128-bit hash, hard links excluded). It only moves files to the Trash and never deletes permanently.
- **History**: per-minute samples (with an optional background recorder), slow moments, and crash, Jetsam and kernel-panic reports explained in plain language
- **Diagnostics**: 16 checks, a health score, adjustable thresholds and evidence with sources
- **Reports**: a printable HTML report and a plain-text summary, worded for the current level
- **Glossary**: click any matching label for an explanation at your level

## OS concepts covered
Processes and scheduling, threads and signals, virtual memory and paging, file systems (inodes, hard links, APFS), I/O and power management, sockets and networking, launchd daemons and agents, protection and least privilege, and fault handling.

## Build and run
Requires [Rust](https://rustup.rs). macOS is the tested platform. The Windows and Linux code paths compile but are untested.

```sh
cargo run --release     # start TaskLens
cargo test --release    # 8 unit tests: safe-trash rules, duplicates, crash parsing, analysis engine
```

Background recorder: `task_lens --collect`. It is installed as a LaunchAgent only if you opt in on the History tab.

Dev aids: `TASKLENS_TAB=cleanup TASKLENS_LEVEL=advanced`, `TASKLENS_SHOT=/path.png` (+ `TASKLENS_SHOT_DELAY=secs`), `TASKLENS_AUTOSCAN=1`, `TASKLENS_WHY=1`, `TASKLENS_REPORT=1 TASKLENS_REPORT_PATH=/path.html`.

## Team
| Name | Student ID |
|------|-----------|
| Ahmed Adel | 192400630 |
| Hamza Akram | 192400601 |
| Saeed Mohamed | 192400604 |
| Jehan Ahmed | 192400193 |
| Mahmoud Sherif | 192400620 |
