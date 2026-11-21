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
