# Phase 3: consistency and product quality

What this round changed, how each change was checked, and what is still only checked in code or on fixtures. "Driven" means the real window was clicked by the scripted driver (`NEMO_MONITOR_SCRIPT`) in a nested session, never on the live desktop. "Unit" means an automated test.

| Finding | What changed | Checked by |
|---|---|---|
| Check-up "Show me" only opened a page | A finding carries an exact target (process = number **and** start time, service = unit, app = name). The page clears filters, switches to the process view, selects the row, scrolls it into view, opens the inspector and says why it was picked. An ended process, or a number reused by another program, is said, not guessed. | Driven (Check-up → leftover process → exact row selected, banner shown); Unit (`find_target`: same name twice, reused number, ended) |
| One identity per application | `core/src/identity.rs`: launcher entries, sandbox ids, interpreters never name an application, helpers follow their parent. Firefox and VS Code are one group each; Wine programs are Windows programs; compositor-started apps are apps. | Unit; classification dump over the 210 processes of the development machine |
| Process table | Kind column short and never cut, sorted by rank; "Started by" drop-down (anyone / me / system); column picker (kept across restarts); cut text gets "…" and a tooltip; arrow keys, Home/End, Enter/Space on rows; the list and inspector share the page height when stacked, so the selection stays visible | Driven (880 px, dark and light); Unit (table accessibility tree) |
| Failed services | Own list in Startup & Services (yours first), reason, log on demand, guarded restart / clear-mark for your own services only, Check-up check with exact target; columns that say the same on every row are hidden; beginners are told why system services are hidden | Unit (parsers; real `systemctl` read on the development machine: 3 failed user services found); Driven with a fixed fake list (the nested session has no user bus). Restart / clear were **not** clicked on a real service |
| Investigation spinner stuck | Attempt tokens, a 10 s limit on the slow measurement, a note when it fails, a late answer for an older question is dropped | Unit (5 cases); Driven (switching question while loading) |
| Investigation covered the page | A panel beside the page (below it when narrow) with its own scroll | Driven |
| History split in two | Charts show recorded readings and the older samples file together, with a line saying which and from when; one compact recording line; no duplicate charts or card | Driven with a generated three-day samples file; Unit (merge) |
| Level forgotten at restart | Saved in the settings file; the settings page no longer overwrites it | Unit (settings round trip); not driven across a real restart |
| Mixed words for load | One scale everywhere: resting, light, moderate, heavy | Driven |
| Swap shown as evidence | Shown only next to real waiting for memory | Unit (existing investigation tests) |
| Overview | Nemo desktop findings are a separate card below the verdict, only when a Nemo shell is running, in plain words (first sentence only for beginners); Technical and Advanced get key readings | Driven (three levels) |
| Light theme | Row colours follow the theme; checked on Processes, Check-up, Overview with the panel | Driven (screenshots reviewed by eye) |
| Accessibility | Chips, toggles, headers, rows and sidebar entries have names and selected state; focus ring; keys | Unit (the accessibility tree egui exports). **Not** tested through the real AT-SPI bus or a screen reader: the nested session has no accessibility bus and a private one could not be set up safely here |
| Idle CPU | 4.0 % → 1.4 % of one core on the Overview (same conditions, old and new binary side by side). Causes: sysinfo's thread pool woke 20 threads each second, and it read the stat files of every thread of every program (about two thousand reads a second) for rows that were then thrown away | Measured in a nested session, 45–60 s each, three pages; Unit (programs that start and end are still tracked) |
| Per-program graphics use | From the kernel's per-open-file counters, only while the Graphics page is open and never when every graphics device is asleep | Unit (Intel and AMD sample files). Real data exists on the development machine (Intel). **AMD and awake NVIDIA hardware were not available**: the NVIDIA driver prints none of these counters, so nothing is listed for it |
| What changed since yesterday | Check-up card: start-up entries added/removed, services failed/recovered, memory behaviour. Names only, one note a day, kept only while history is on, erased with the history | Unit |
| Notifications | Evaluated, not built: see `NOTIFICATIONS.md` | — |

## Run-time numbers

Nested session, same page, old and new binary one after the other: Overview 4.04 % → 1.44 %, Processes 4.13 % → 1.69 %, Performance 4.00 % → 1.47 % of one core. A 10-minute run on the Technical Overview: 1.74 % of a core, memory 123.3 → 126.5 MB (+3 MB, slowing), 15 threads and about 490 open files throughout.

## Still open

- Real-hardware checks: AMD, awake NVIDIA, hybrid switching, a discharging battery. Battery cost was not measured (the machine was on mains).
- A screen-reader pass with Orca on a real session.
- The monitoring level across a real restart, and the service buttons on a real failed service.
- `px/` is frozen (`px/FROZEN.md`).
