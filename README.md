# Nemo Monitor

**A system monitor for Linux that explains what it shows**, in the look of the [Nemo desktop](https://github.com/HamzaAkramv15/nemo).

It answers the questions people actually have: *Is my computer okay? What is using it? Why is it slow? What happened last night?* A beginner gets plain words and what to do; someone technical gets real units and terms; an expert gets raw counters, identifiers and the file each number was read from. The three views are one key press apart (`1` `2` `3`).

![Overview, beginner view](docs/screenshots/overview-beginner.png)

> The pictures in this README are taken with a demo mode (`NEMO_MONITOR_DEMO=1`) that replaces the names of programs that are not part of the system with common application names, so they do not show what was running on the machine they were taken on. Everything else (hardware, sensors, memory, drives) is real.

## What it does

**Overview.** A verdict you can trust (the Nemo desktop's own findings are a separate card below it, only on a Nemo desktop), the four resource tiles (speed, memory, storage, internet), a "Why?" on each, and the busiest programs, each one a link to it in Processes. The verdict names the findings that cause it; it never calls a computer unhealthy because Linux is using its memory well (see *Memory* below).

**Processes.** Every program, grouped by application or one by one (the selection is kept when you switch). Search, sort, and filter by what a process *is*: an app, part of the system, a background service, an app helper, a command-line program, or unknown. The class comes from evidence, strongest first, and says how sure it is (confirmed or inferred): the kernel, the systemd control group the process lives in, a known-program table, and only then where its file is. An executable in `/usr/bin` is not an application because of that; a command run in a terminal is not an application because it lives in the terminal's group. The inspector shows the evidence, the unit, the package that owns the file (asked of `rpm`, `dpkg` or `pacman`, on demand), lineage, resources over time, command line and sockets, and the real memory of an application (proportional set size, so shared libraries are not counted once per process). Actions: end, pause, resume, lower priority, force end. A policy refuses PID 1, this monitor, the session's critical components and other users' processes, and a disabled button says why.

![Processes](docs/screenshots/processes.png)

**Performance.** Six tabs in one place: Processor (per-core load), Memory, Graphics, Storage, Network, Power & heat.
- *Memory* shows used, reclaimable cache and empty, and says that cache is not lost memory. "Is memory a problem" is one shared definition: programs waiting for memory (the kernel's pressure numbers), sustained swap traffic, or almost nothing left to start things with. Swap that is merely occupied counts for nothing.
- *Graphics* lists every graphics device by name, tells the chip inside the processor from a separate card, and shows load, video memory, clock, temperature and power where the driver gives them. A sleeping card is never woken to be read; a card switched off by a hybrid laptop's firmware is a normal state said in words. Intel load is estimated from the engine's idle residency and labelled as an estimate.
- *Power & heat* reads the battery (draw, wear, cycles, time left), temperatures, fans, heat-slowdown counters and, when allowed, the processor's own power. A reading the system only gives to an administrator says so and shows the command.

![Graphics on a hybrid-graphics laptop](docs/screenshots/graphics.png)

**Startup & Services.** What starts by itself, sorted into apps of yours, services you added and the system's own (beginners see the first two). Each item says why it starts. Your own autostart entries and user services can be turned off and on from here, after a confirm that states exactly what will happen; the system's services are never touched.

**History.** One switch decides whether a history is kept (off by default, local only). Charts show a reading over time with its lowest, average and highest, and the programs that were busiest at the highest point. Events (crashes, memory kills, heat slowdowns, findings) sit on the same axis. An optional systemd user service keeps recording while the window is closed.

**Check-up.** The computer's checks, the Nemo desktop's own findings (with the doctor's rows under each), and the readings with where each comes from. "Show me in …" takes a finding to the page that explains it.

**Find out why.** Eight investigations (slow, hot, battery, memory, disk, start-up, network, crashes). Each answer shows what was found, the measurements, the likely causes, what was ruled out, what to do, how sure it is and what it cannot see. "Nothing found" and "cannot tell" are answers.

![The "Why is my computer slow?" investigation](docs/screenshots/investigation.png)

**This computer.** Machine, processor, memory, drives, battery, graphics, screens, sound and USB, without serial numbers. Settings: how long to keep the history, and a host for the network test.

## The three views

| | Beginner | Technical | Advanced |
|---|---|---|---|
| Overview | verdict, four tiles | adds sparklines, load, heat and power | adds every reading with its id and source |
| Processes | apps, bars against the busiest, plain words | adds Kind, filters, units | adds PID, parent, threads, nice, virtual memory, lifetime I/O |
| Memory | one sentence about cache | used / cache / empty | counters and pressure |

![Overview, advanced view](docs/screenshots/overview-advanced.png)

Light and dark follow your Nemo style files, and the window works from about 560 px wide (the sidebar turns into icons).

| | |
|---|---|
| ![Light theme](docs/screenshots/overview-light.png) | ![Russian](docs/screenshots/overview-ru.png) |

## Languages

English, Russian and Brazilian Portuguese, on the language the desktop is set to (the same choice every Nemo program uses). The tables are `src/i18n_ru.rs` and `src/i18n_pt_br.rs`. `NEMO_MONITOR_TOUR=out.txt NEMO_MONITOR_LANG=ru nemo-monitor` visits every page at every level and writes the labels that had no translation.

## Keys

`1` `2` `3` choose the view · `Alt+1` … `Alt+7` open the seven sections · `Alt+,` settings

## Install

```sh
./install.sh            # builds with cargo and installs ~/.local/bin/nemo-monitor and the launcher entry
./install.sh --uninstall
```

Requires Rust to build. At run time it uses `/proc`, `/sys`, `ss`, `systemctl`, `coredumpctl` and the journal; `nvidia-smi` for an NVIDIA card that is awake; `smartctl` (optional) for drive health. Nothing needs root; what would, says so.

## How it stays light

At rest the monitor uses about 1.4 % of one core (measured: 4.0 % before it stopped reading every thread of every program each second), and its memory grows by roughly 3 MB in ten minutes (a 10-minute run, thread and file-handle counts steady). The window reads its numbers every few seconds and does no work for pages you are not on. The recorder's pass over the real machine is tested to stay under 25 ms (`core/src/recorder.rs`, test `cost`), and the background recorder passes once a minute. Per-process classification reads one file per new process and is remembered for as long as the process lives.

## Honest limits

- Linux does not report network speed per application or energy per process without privileges. This is said once on the page, not worked around.
- A drive's health (S.M.A.R.T.), the processor's own power and the memory modules' type and speed need an administrator. The page says so and shows the command to run yourself.
- Intel graphics load is an estimate from idle residency; AMD and NVIDIA numbers come from the driver and `nvidia-smi`.
- The process class is inferred, and marked with a `?`, when the system gives no stronger evidence; where nothing is known it says Unknown.
- Not tested with a real screen reader (Orca) or on a discharging battery; the accessibility tree is covered by a test, the battery cost is not measured.
- Developed and tested on Fedora with an Intel laptop and a hybrid-graphics machine whose dedicated card is switched off by the firmware. AMD and an awake NVIDIA card are covered by tests on fake sysfs trees, not by hardware.

## Development

```sh
cargo test --release --workspace      # the tests (core and window)
cargo build --release
```

- `core/` is the data and logic with no UI: collectors read files through a root so tests can use fake trees, a SQLite history, the shared memory interpretation, the investigations, the process classifier.
- `src/` is the egui window. `px/` is an experiment drawing the same core with `nemo-px` (not used by the launcher).
- **Driving the real window:** `NEMO_MONITOR_SCRIPT=steps.txt NEMO_MONITOR_SHOTS=dir` runs a script of `click TEXT`, `key Alt+3`, `level 2`, `select NAME`, `has TEXT`, `shot NAME`… with genuine pointer and key events, and saves pictures. The process actions, the recording switch, the navigation and every page were checked this way.
- Other switches: `NEMO_MONITOR_TAB=`, `NEMO_MONITOR_LEVEL=`, `NEMO_MONITOR_LANG=`, `NEMO_MONITOR_THEME=light|dark`, `NEMO_MONITOR_SIZE=WxH`.
- Docs: [`docs/UX-AUDIT.md`](docs/UX-AUDIT.md) (what the first audit found and what was done), [`docs/PHASE3.md`](docs/PHASE3.md) (consistency round: what each fix was checked with, and what is still unchecked), [`docs/NOTIFICATIONS.md`](docs/NOTIFICATIONS.md), [`docs/PHASE2.md`](docs/PHASE2.md) (what was recovered, added and what is still open), [`docs/AUDIT.md`](docs/AUDIT.md) (the first audit of the fork).

## Credit and licence

A fork of [TaskLens](https://github.com/ahmedido8090-art/TaskLens), an Operating Systems course project by Ahmed and friends (its original README is kept in [`docs/UPSTREAM-README.md`](docs/UPSTREAM-README.md)). The upstream repository carries no licence file, so the original code stays the property of its authors; this fork is published with their knowledge. The bundled fonts are Noto Sans (SIL OFL, `assets/OFL-notosans.txt`) and Tiny5 (SIL OFL).

