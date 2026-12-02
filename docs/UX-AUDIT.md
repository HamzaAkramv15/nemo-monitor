# UX audit: findings and what was done

The audit (2026-12-02) ran the real app in a nested session at about 565 px wide and read every page at beginner level plus the advanced pages that differ.
This file maps each finding to the change, and says what is still open.

| Finding | What was done | Where |
|---|---|---|
| The verdict cried wolf (1.4 GB of swap = "needs care") | Swap that is only occupied is no longer a problem. Memory pressure is judged from the kernel's own numbers (`/proc/pressure/memory`) and sustained swap-out traffic (`/proc/vmstat`). One `Verdict` (word, score, reasons) feeds Overview and Check-up, and a warning keeps the score out of the green band. | `core/src/diagnostics.rs` (`memory_pressure_sev`, `verdict`), tests `verdict_tests` |
| Overview and Diagnostics contradicted each other | Both read `verdict()`. The sentence names the findings that cause it ("Because: …"). | `src/ui/overview.rs`, `src/ui/diagnostics.rs`, `src/ui/mod.rs::verdict_sub` |
| 15 sidebar entries | Seven sections (Overview, Processes, Performance, Startup & Services, History, Check-up, This computer) with tabs inside them, and a gear for Settings. Cleanup is inside Storage ("Free up space"). Investigate is no longer a page. Details is the "Readings" tab of Check-up. | `core/src/state.rs` (`Section`, `Tab`), `src/app.rs` |
| Investigations hidden | "Why is it slow?" on Overview, "Why?" on every tile, and buttons on Performance. The answer opens in a window with a "Show me in …" button. All eight questions remain reachable from the window. | `src/ui/investigate.rs` |
| No GPU view | Performance → Graphics: every graphics device, integrated or dedicated, named from pci.ids, with load/memory/clock/temperature where the driver gives them. A sleeping or firmware-disabled card is a normal state in words and is never woken to be read. | `core/src/collect/gpu.rs` (`describe`, `kind_of`), `src/ui/graphics.rs` |
| 104 system services at beginner level | Startup items are classified as apps of yours, services you added, and the system's own (unit file location / autostart scope). Beginners see the first two and are told how many are hidden. | `core/src/linux.rs` (`start_kind`), `src/ui/startup.rs` |
| EFI, boot, portal and loop "drives" | Volumes are classified (user / system / virtual). Beginners see the person's drives with friendly names. Advanced can show virtual mounts. | `core/src/volumes.rs`, `src/ui/storage.rs` |
| Identical "barely working" bars | Beginner bars are drawn against the busiest app on the list, with the number and the word. | `src/ui/processes.rs` |
| Process list squeezed by the inspector | List and inspector stack when there is not room for both (`split`); columns stack (`columns`); the Diagnostics panes stack. | `src/widgets.rs` |
| Two recording mechanisms | One switch on History decides whether anything is recorded. Under it, an optional "also record while this window is closed" (the systemd user service). Settings only has how long to keep it. Turning the switch off also stops the background service. Existing history is kept (the switch starts on if there was any). | `src/ui/history.rs::recording_control`, `src/ui/prefs.rs` |
| Duplicate and "not measured" network cards | The per-app card is not drawn when it has nothing; the limitation is said once. | `src/ui/network.rs` |
| Health count repeated and unnamed | The summary names the findings; the doctor's own rows for a finding are shown under it (matched by the finding's id, never by guessing from words). | `src/ui/health.rs` |
| Amber "drive health not reported" | Neutral colour. | `src/ui/storage.rs` |
| Cleanup button overlapping its text | Button under the text. | `src/ui/cleanup.rs` |
| Tagline row next to the level switch | Moved into a "?" tooltip. Explanation banners open once and stay folded afterwards (remembered in `seen.txt`). | `src/app.rs`, `src/widgets.rs::about` |
| macOS and TaskLens wording | Process knowledge base rewritten for Linux (systemd, niri, pipewire, Flatpak, AppImage, kernel threads, Firefox helpers). Power & heat now reads the real sensors instead of macOS `pmset` data. Diagnostics, why, storage, network, history, glossary, cleanup texts reworded. | `core/src/knowledge.rs`, `src/ui/performance.rs`, `core/src/diagnostics.rs`, `src/glossary.rs`, … |
| English only | A table per language (`i18n_ru.rs`, `i18n_pt_br.rs`) on the shared `nemo_px::i18n` language choice; `tr` and `trf` in `src/i18n.rs`. `NEMO_MONITOR_TOUR=FILE NEMO_MONITOR_LANG=ru` visits every page at every level and writes the labels with no translation. | `src/i18n*.rs`, `src/app.rs` |

## What is still open

- Some mono-spaced rows in Readings, Hardware and the advanced Memory card run past the edge at about 560 px; the page scrolls sideways instead of cutting them.
- The tour reports about 50 labels per language that are numbers, ids or file names (not text to translate) and a handful of long technical sentences in the advanced Storage and Memory cards that stay in English.
- Per-application network rates and per-process energy do not exist on Linux without privileges; this is said once, not worked around.
- The light theme was checked on Overview only.
- `nemo-monitor-px` (the experiment drawn with nemo-px) is built but not used by the launcher.
