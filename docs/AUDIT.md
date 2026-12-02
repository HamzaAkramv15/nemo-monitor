# Audit of Nemo Monitor (the TaskLens fork), 2026-12-02

Honest status per feature, from the source and from one real machine (an ASUS TUF F15, Fedora 45; the readings below come from
`cargo run -p nemo-monitor-core --example dump`). Four words: **done** (works, tested), **partial** (works but not all of it, or untested),
**advertised only** (the screen promises it, the Linux data is not there), **missing**. Written before the new collectors; the right column says what the plan does.

## What the code is
~10.7k lines: `core` (readers, history, diagnostics, explanations, the desktop's health; no UI crate, a test checks that) and the egui app. macOS and Windows code paths
are kept as upstream wrote them and **are not tested here**; on Linux they are skipped. Tests: 27 in the core, 5 in the app (the parsers of `/proc`, `lsblk`, `ss`,
autostart files, coredumps, OOM lines, shutdown lines; the health JSON).

## Readings

| Feature | Status | Source and evidence | Plan |
|---|---|---|---|
| CPU total and per core, frequency, brand | done | `sysinfo`; real machine: 16 cores, 1700 MHz, i7-13620H | M1 adds governor, throttling, RAPL |
| CPU speed cap (`speed_limit`) | done | cpufreq `scaling_max` / `cpuinfo_max`; real: 100 % | kept |
| Load average, uptime, kernel, OS | done | `sysinfo`; real: 4.57 / 4.99 / 3.53 | kept |
| Memory and swap totals and use | done | `sysinfo`; real: 6226 of 15599 MiB, swap 1357 of 8191 | M1: PSI pressure, zram, reclaim |
| VM statistics (`/proc/meminfo`, `/proc/vmstat`) | partial | parsed (tested); the page names them in macOS words (wired, compressed) | M1 renames for Linux, adds pressure |
| Processes list | **was wrong, fixed in M0** | `sysinfo` lists every *thread* as a process on Linux: 1,882 "processes" where `ps -e` shows 461 (255 of those are kernel threads). Now threads are filtered: 206 programs, test added | M1: inspector |
| Process actions (end, kill) | partial | exists; no suspend/resume, nice, ionice, affinity; no refusal list for protected processes | M1 |
| Disks and mount points | done | `sysinfo`; real: `/`, `/boot`, `/boot/efi` | kept |
| Disk I/O throughput | partial | read/write bytes per second only; no IOPS, latency, queue depth | M1 (`/proc/diskstats`) |
| Drive identity | **was wrong, fixed in M0** | `findmnt` names a btrfs root `/dev/nvme0n1p7[/root]`; the bracket made the match fail and the page said no drive information. Now matched (test added); real: `/dev/nvme0n1` | kept |
| Drive health (SMART) | partial | `smartctl -H` when allowed; on this machine it is not allowed and the field is empty, shown as "n/a" instead of "needs permission" with the fix | M1: a state and the one-line fix |
| Network interfaces and speeds | done | `sysinfo`; real: 3 interfaces | M1: errors, drops |
| Connections | done | `ss`; real: 34 | M1: per process |
| **Per-app network speed** | **advertised only on Linux** | needs macOS `nettop`; on Linux the card says "not measured on Linux yet" (honest since an earlier fix) | stays unavailable, said once; connections per process instead |
| **Per-app energy impact** | **advertised only on Linux, and the wording is wrong** | macOS only; on Linux the card says "Measuring… (the system needs a few seconds)" **forever**. Linux has no per-process watts | M1: the card is replaced by measured system draw and the running apps, with the sentence that per-process watts do not exist |
| Battery percent, state, wear | done | `power_supply`; real: 73 %, discharging, wear 83 % | M1: measured draw, runtime from the rate |
| Battery cycle count | partial | this battery reports `0`, shown as none (right), but not explained | M1: "not reported by this battery" |
| Sensors (temperatures, fans) | **missing** | `thermal` check exists but only from the speed cap; `hwmon` is not read | M1 |
| GPU | **missing** | nothing reads any GPU (this laptop's NVIDIA card is off by choice and must read "off", not as an error) | M1 |
| Memory pressure (PSI) | **missing** | | M1 |
| Hardware identity | partial | model, chip, memory (real: ASUS TUF Gaming F15, i7-13620H, 15 GB); no PCI/USB/display list | M1 |
| Crashes | partial | `coredumpctl` and OOM lines parsed (tests); real: 70 found; macOS crash reports are not read | M2 events |
| Shutdown reason | partial | `last -x` lines parsed (tested) | M2 |

## Screens

| Screen | Status | Notes |
|---|---|---|
| Overview | done | three layouts by level; now carries the desktop's health sentence |
| **Health** (new, MH1) | done | the desktop's findings, checks, resilience, the report; tested against fixtures and the real shell |
| Processes | partial | table, sort, search, detail; threads fixed; inspector missing |
| Performance | partial | CPU and memory charts good; the energy card is wrong on Linux (above) |
| Startup & services | partial | autostart files and user units; system services, timers, failed units, boot time missing |
| Storage | partial | space and the drive; no latency, no SMART state |
| Network | partial | speeds, interfaces, connections; per-app is unavailable on Linux |
| Cleanup | done | Trash-based, never offers keys or settings; caches, large files, duplicates; no old kernels, orphan packages, Flatpak runtimes |
| History | partial | `samples.csv` and a background recorder (systemd user unit); CSV, not a database; no events axis |
| Diagnostics | done | 17 checks with the three levels; evidence per check; some thresholds are fixed numbers |
| "Why" analysis window | partial | one general analysis; not per question |
| Report | done | the plain-text report of the diagnostics |
| Glossary and levels (beginner / technical / advanced) | done | |

## Quality
- **Fixed in M0**: the thread-as-process list; the missing drive on btrfs roots.
- **Fragile**: readers call `Command::new` on tools (`lsblk`, `ss`, `findmnt`, `smartctl`, `systemctl`, `coredumpctl`) with no timeout; the new code uses a timeout (`nemo::run_exe`).
- **Dead code** the compiler reports: `thread_counts`, `parse_units`, `read_startup_linux` (a second copy of what `linux::startup` does), `EnergyApp.pid`, `Palette.shade`.
- **Duplicated**: `run()` and `read()` helpers exist in `data.rs` and `linux.rs`.
- **No budget test yet** for the idle cost of the recorder or the open window (M0, below).
- **Licence**: TaskLens has none. An original author of TaskLens is the author of Nemo and has said they authorise this work; the other authors' consent for a licence file is not recorded, so
  the repository does not carry one and the monitor is not packaged outside this machine until that is settled (see `NOTICE.md`).
