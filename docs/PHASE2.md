# Phase 2: what was missing, recovered, added, verified, and what is still open

Written 2026-12-03, after the work. Nothing here is "mostly done": each item says what was done and what was not.

## 1. What the application was missing

- **One definition of a memory problem.** Four places decided it separately, and two of them (the "Why is it slow?" analysis and the History's slow moments) still treated more than 3–4 GB of *occupied* swap as a memory problem. The Overview and Performance colours came from how full memory looked.
- **Process classes were hard to reach.** The class (app, system, service, helper, command line, unknown) appeared only as a pill in the inspector and as a column in the beginner table. No filter, no column or sort in the technical and advanced tables, and a group took its class from whichever helper had the most memory.
- **Classification was guesswork from paths and names.** An application started from a terminal was an "app"; an unknown program under `/usr/bin` was an "app" too, with nothing said about how sure that was.
- **Hardware was thin.** No memory, drive or battery facts, and nothing said why the memory modules could not be read.
- **Intel graphics showed a clock and no load.**
- **Startup items could be listed but not managed**, and nothing said why something starts.
- **History could show a spike but not who caused it.**
- **No way to drive the real window in a test**, so "process actions and recording controls not exercised interactively" stayed true.

## 2. Valuable things that had been removed or weakened (git history reviewed against `cd38937`, the TaskLens baseline)

| Was | Now |
|---|---|
| Kind column only in the beginner grouped table | Kind column, filter chips with counts, and sorting in every table at every level |
| "Hide system items" toggle on Startup | Apps / services you added / system / all, with counts |
| Cleanup as a page | Inside Storage ("Free up space"); every function is still there |
| Investigate as a page | A window opened from Overview, tiles and Performance; all eight questions are in it |
| History's background-recording card | One switch on History, with the background service under it |
| The slow-moments detector | Kept, with the memory test replaced by the shared one |
| Per-process network and energy (macOS-only data) | Not available on Linux without privileges; said once, not faked |
| macOS wording, `launchd`, `pmset`, Finder | Removed on purpose |

Nothing else of value was found missing in the history of the Processes, Startup, Storage, Network, Performance and History pages: their capabilities are the baseline's plus what this fork added.

## 3. What was recovered, and how it was improved

The class of a process (see 8) is visible and usable everywhere: a **Kind** column (a `?` marks an inferred class), **filter chips** with counts (All, Apps, System & services, App helpers, Command line, Unknown; beginners get All, Apps, System), and **sorting by Kind** in grouped and individual tables. The inspector explains the class in words and shows the evidence.

## 4. Existing features substantially improved

- **Processes:** class filter/column/sort, a classification block (evidence, origin, unit, package), real memory (PSS) for an application, the application/process switch that keeps the selection, links from the Overview's program names, a toolbar that wraps.
- **Memory (every page):** `core/src/memstate.rs` is the one definition. The Memory check, the swap check, "Why is it slow?", the History slow moments and the colours of the memory figures all use it. Samples now record the pressure and swap-out of each minute (old rows still read; their pressure is "unknown").
- **Startup & Services:** "Why does it start?", the confirmed turn-off/on.
- **Timeline:** the highest point and who was busy then.
- **Hardware:** memory, drives, battery.
- **Graphics:** Intel load and actual clock.

## 5. Unfinished workflows completed

- Light theme: every page at beginner level was looked at (before: Overview only).
- Process actions and the recording switch: exercised with real injected clicks (see 11).
- Overflow at narrow widths: fixed in Hardware, Health and Startup; see 12 for what remains.
- Russian and Portuguese: 793 entries; the tour now reports about 50 labels per language, almost all numbers, identifiers and file names.

## 6. New features

1. Process classification from the control group, with confidence and origin (8).
2. Package ownership of a program, on demand.
3. Real memory (PSS) of an application.
4. The shared memory interpretation (5 in the brief; 4 above).
5. Intel GPU load estimate from RC6 residency.
6. Safe turn-off/on of your own startup apps and user services, with a confirm that states the exact change (`core/src/startctl.rs`; names are validated, the system's units are refused, a short list of session-critical units is refused even in the user's manager).
7. "What was happening then" on History charts (`core/src/peak.rs`).
8. Hardware: memory, drives, battery, and denied facts with their command.
9. Alt+1…7 for the sections.
10. A scripted driver for the real window (`src/drive.rs`) and a demo mode for pictures.

Considered and not built: a per-process GPU column (Linux gives it only to the process's owner through `fdinfo`, driver by driver; not reliable enough to show as a column), service dependency graphs, and a startup-time impact estimate (it needs `systemd-analyze blame` per unit and is only meaningful for boot, which the "Why was the start slow?" investigation already covers).

## 7. Design and usability

Kept: the colours, pixel headings, notched cards, the segmented gauge. Changed: class chips instead of hidden class information; the sidebar hint mentions Alt+1…7; wrapped toolbars; denied facts show the command with a Copy button.

## 8. Process classification and resource attribution

Evidence, strongest first: kernel thread; systemd control group (`app-*.scope` = started by the desktop, `system.slice/x.service` = a system service, `session.slice` = part of the session, `session-N.scope` = from a login); a known-program table; and only then the path, which alone gives an *inferred* class. A command run in a terminal lives in the terminal's application group, so a process inside a terminal's group that is not the terminal itself is a command line (inferred). A group takes its class from its own root process, not from its biggest helper. `core/src/classify.rs`, 7 tests.

Resource attribution: application totals sum their processes' CPU and resident memory (threads are not counted separately); the real memory of an application is its summed PSS; the inspector says which is which. Disk is summed per application. GPU, network and energy are not attributable per process on Linux without privileges, and are not shown per process.

## 9. Hardware and Linux support

Intel: clock, estimated load, temperature where exposed. AMD: `gpu_busy_percent`, VRAM, hwmon (tests on fake sysfs only). NVIDIA: `nvidia-smi` only while the card is awake (tests on fake data only). A hybrid laptop's sleeping card is never woken. Memory modules' type and speed, drive health and the processor's own power need an administrator and say so. Real hardware here: an Intel i7-13620H laptop whose dedicated NVIDIA card is switched off in firmware; no AMD or awake-NVIDIA machine was available.

## 10. Performance and overhead

The recorder test requires an average pass under 25 ms (it measures well under that here). The window does no collection for pages that are not shown. Classification is cached per process. Not measured: the window's own CPU over a long run; the scripted driver and the nested sessions were not instrumented for this.

## 11. Tests and real-interface verification

- 141 core tests and 15 window tests pass (`cargo test --release --workspace`).
- Real clicks (the driver injects pointer and key events): the seven sections by `Alt+1…7`, every Performance tab, the class filter chips, selecting a process, the view switch, the investigation window and "Show me in …", the recording switch on and off, and the process actions. Checked against the system, not the screen: **Pause** left the process in state `T`, **Lower priority** made its nice value 10, **Force end** removed it. (A first attempt appeared to work and did not: the click had landed outside the visible part of a scrolled page. The driver now scrolls to a control before clicking it, and the actions were re-run.)
- The startup turn-off/on was tested on a temporary file and by validation of names, not by switching a real service.
- Pictures of every page at all three levels, dark, light (beginner level), at about 560 px and about 880 px wide, and in Russian and Portuguese (the tour, plus pictures of two pages in Russian).
- Not exercised with real hardware: AMD, awake NVIDIA, a battery discharging under load.

## 12. Still open

- At about 560 px, a few mono-spaced lines (the advanced Memory card's counters, the Check-up button row, the advanced Network statistics) run past the edge; the page scrolls sideways.
- The light theme was looked at on every page at beginner level only. The table's alternate rows are bright white in the light theme.
- About 50 labels per language are untranslated: numbers, identifiers, file names, and a few raw technical sentences in the advanced Storage and Memory cards.
- No keyboard navigation inside tables (arrow keys on rows) and no screen-reader pass of the new widgets.
- The `px/` experiment is not used and not maintained.
- `nemo-px` is still pinned at 3.2.2 for the window.
- Nothing was released; the pictures were produced with demo-mode names.
