//! "Click anything to learn more": a glossary keyed by the labels the UI already shows.
//! Any label that matches a term becomes clickable (see widgets::term_label).

use eframe::egui::{self, Align2, RichText};

use crate::level::Level;
use crate::theme::*;

pub struct Term {
    pub keys: &'static [&'static str],
    pub title: &'static str,
    pub b: &'static str,
    pub i: &'static str,
    pub a: &'static str,
}

pub const TERMS: &[Term] = &[
    Term { keys: &["cpu", "processor", "cpu %", "utilisation", "cpu utilisation", "cpu now", "busy"], title: "CPU (processor)",
        b: "The processor is your computer's brain. It does the actual thinking for every app. 'Busy 50%' means it spent half its time working and half waiting.",
        i: "The CPU executes the instructions of every running program. Utilisation is the share of time its cores were busy. Short spikes are normal; sustained 90%+ means something is monopolising it.",
        a: "Utilisation = non-idle time / wall time per logical CPU, from /proc/stat deltas each second. Per-process CPU% is relative to ONE core, so it can exceed 100 on multi-core machines." },
    Term { keys: &["cores", "logical cores", "topology", "physical cores"], title: "Cores",
        b: "A core is one 'worker' inside the processor. More cores means more things can happen at the same moment.",
        i: "Logical CPUs (threads) are what the system schedules onto; physical cores are the real units, and one core can run two threads (SMT). Many recent Intel processors mix fast performance cores with power-saving efficiency cores.",
        a: "Physical cores vs logical CPUs from /proc/cpuinfo and /sys/devices/system/cpu/cpu*/topology. Hybrid processors have P-cores and E-cores with different maximum clocks; the scheduler prefers P-cores for busy threads." },
    Term { keys: &["load average", "load", "load 1 / 5 / 15", "load 1/5/15", "load / core", "per-core load", "load average (1 min)"], title: "Load average",
        b: "How many programs are waiting in line for the processor. Low means no queue; high means things have to wait their turn.",
        i: "The average number of tasks that were running or waiting for a core over 1, 5 and 15 minutes. Compare it with your core count: above it means queueing.",
        a: "Exponentially damped moving average of the run-queue length (runnable plus uninterruptible threads), from /proc/loadavg. Divide by logical CPUs for a saturation ratio." },
    Term { keys: &["memory", "ram", "memory (ram)", "ram in use", "used", "ram used", "memory in use"], title: "Memory (RAM)",
        b: "Memory is your computer's desk: the more space, the more things it can keep in front of it. A full desk is normal; the system fills it on purpose to work faster.",
        i: "RAM holds the data of running programs. Linux fills free RAM with the file cache on purpose and gives it back when a program asks. What matters is whether programs wait for memory, not how full it looks.",
        a: "'Used' here is MemTotal − MemAvailable, and MemAvailable already counts the reclaimable cache. Real pressure is in /proc/pressure/memory (programs waiting for memory) and in sustained swap traffic (/proc/vmstat pswpin/pswpout)." },
    Term { keys: &["swap", "swap used", "swap used / total", "swapins", "swapouts"], title: "Swap",
        b: "When the desk is full, your computer puts some things in a drawer on the drive. That works but is slower, so heavy swapping makes everything feel sluggish.",
        i: "Swap is drive space used as overflow when RAM is full. A little is fine; lots that keeps growing means you need to quit apps or add memory.",
        a: "A swap partition, file or zram device. Occupancy alone is not pressure: the kernel parks cold pages there early on purpose. Watch the swap-out rate (/proc/vmstat pswpout) and the memory pressure numbers." },
    Term { keys: &["compressed", "compressed memory", "compressor", "zram"], title: "Compressed swap (zram)",
        b: "Before using the slow drive, the system can squeeze idle memory into a smaller space in memory itself, like vacuum-packing clothes.",
        i: "zram is a compressed block device in RAM used as swap (typically 2-3x), so fewer pages go to the drive.",
        a: "/sys/block/zram0/mm_stat: original vs compressed size. Fast to read and write, so zram swap hurts far less than swap on a drive." },
    Term { keys: &["wired", "active", "inactive", "speculative", "file-backed", "anonymous", "free"], title: "Memory page states",
        b: "The system sorts memory into groups: in use by programs, kept ready as cache (given back when needed) and completely empty.",
        i: "Used = what programs hold. Cache = recently used file data that can be reclaimed instantly. Free = untouched. Cache is not wasted: it makes the computer faster.",
        a: "From /proc/meminfo: MemTotal, MemFree, MemAvailable, Cached, Buffers, SReclaimable, Shmem, Dirty, Active/Inactive(anon|file)." },
    Term { keys: &["waiting for memory", "memory pressure", "pressure", "psi"], title: "Waiting for memory",
        b: "How much of the time programs had to wait because memory was short. Near zero is healthy, even when memory looks full.",
        i: "The kernel's pressure number (PSI): the share of the last seconds that some program stalled waiting for memory. Around 10 % is felt as sluggishness.",
        a: "/proc/pressure/memory: 'some' = at least one task stalled, 'full' = all non-idle tasks stalled; avg10, avg60 and avg300 are moving averages in percent." },
    Term { keys: &["file cache", "cached", "kept ready"], title: "File cache",
        b: "Spare memory the computer uses to keep files it may need again. It is given back the moment a program asks, so it does not count as used.",
        i: "The page cache holds recently read and written file data. It is reclaimable, so MemAvailable counts it as available.",
        a: "Cached + Buffers + reclaimable slab in /proc/meminfo. Dirty pages are cache waiting to be written to disk." },
    Term { keys: &["rss", "resident", "resident memory", "memory use"], title: "Resident memory (RSS)",
        b: "How much real memory a program is holding right now.",
        i: "Resident set size: the part of a process's memory actually in RAM at this moment.",
        a: "VmRSS from /proc/PID/status. Shared pages (libraries) are counted in every process that maps them, so RSS values do not sum to total RAM." },
    Term { keys: &["virtual", "virt", "virtual memory", "virt / rss"], title: "Virtual memory",
        b: "A promise of space a program has reserved. It is usually far bigger than what it really uses, so the big number is normal and nothing to worry about.",
        i: "The address space a process has reserved. Most of it is never backed by real memory.",
        a: "VmSize from /proc/PID/status: all mapped address space including reserved ranges (tens of GB is normal for browsers)." },
    Term { keys: &["pid", "ppid", "process id"], title: "PID / PPID",
        b: "Every running program gets a number so the computer can tell them apart. PPID is the number of the program that started it.",
        i: "PID is the process ID. PPID is the parent's PID, i.e. who launched it. systemd is PID 1.",
        a: "Process identifiers are recycled from a wrapping counter. A process whose parent exits is re-parented to PID 1 (or the nearest subreaper)." },
    Term { keys: &["thr", "threads", "thread"], title: "Threads",
        b: "A program can do several things at once by splitting its work into threads, like a kitchen with several cooks.",
        i: "Threads are independent flows of execution inside a process that share its memory.",
        a: "Threads from /proc/PID/status (Threads:), `ps -L`. Many idle threads are normal for GUI apps and browsers that use worker pools." },
    Term { keys: &["nice", "nice / priority", "nice / priority"], title: "Nice value",
        b: "How politely a program shares the processor. Higher 'nice' means it lets others go first.",
        i: "Scheduling niceness from -20 (highest priority) to 20 (lowest). Background jobs usually have a positive value.",
        a: "The nice value (-20..19) weights a task in the CFS/EEVDF scheduler; real-time and deadline policies ignore it. Raising it needs no privilege; lowering it does." },
    Term { keys: &["cpu time"], title: "CPU time",
        b: "The total time a program has spent actually thinking since it started.",
        i: "Cumulative processor time consumed by a process (user + system).",
        a: "ps TIME: sum of user and system time across threads. Long-lived daemons accumulate hours legitimately." },
    Term { keys: &["state"], title: "Process state",
        b: "What a program is doing right now: running, sleeping while it waits, or finished but not cleaned up (zombie).",
        i: "R = running, S = sleeping, I = idle, T = stopped, Z = zombie.",
        a: "State letters from /proc/PID/stat. Z processes have exited but their parent has not reaped them with wait(2)." },
    Term { keys: &["zombie", "zombie processes"], title: "Zombie process",
        b: "A finished program that was never fully tidied away. It uses no resources and disappears on restart.",
        i: "A process that has exited but whose parent has not collected its exit status.",
        a: "Entry remains in the process table until the parent calls wait(2) or exits, after which PID 1 reaps it." },
    Term { keys: &["kernel", "kernel_task", "kworker"], title: "Kernel",
        b: "The core of the operating system. It manages hardware and shares resources between programs. Names like 'kworker' are the kernel's own helpers; they are not programs you can close.",
        i: "The Linux kernel schedules processes and manages memory and drivers. Its threads (kworker, ksoftirqd) show kernel work such as disk and network I/O.",
        a: "Kernel threads have no executable and are children of kthreadd (PID 2). Their CPU time reflects I/O completion, softirqs and RCU callbacks." },
    Term { keys: &["systemd", "unit", "units", "runatload", "keepalive", "keep"], title: "systemd",
        b: "The first program the system starts. It launches and watches over background helpers, restarting them if they stop.",
        i: "systemd is PID 1. An enabled unit starts at login or boot; Restart= makes it start again when it exits.",
        a: "Units live in /usr/lib/systemd/{system,user}, /etc/systemd/system and ~/.config/systemd/user. Restart= can be no, on-failure, always, …; sockets and timers start units on demand." },
    Term { keys: &["smart", "s.m.a.r.t.", "s.m.a.r.t. status", "drive health", "health"], title: "S.M.A.R.T.",
        b: "A built-in self-check that drives run on themselves. 'Verified' means the drive reports no signs of failing soon.",
        i: "Self-Monitoring, Analysis and Reporting Technology. Reading it needs smartmontools and administrator rights, so this monitor often cannot show it.",
        a: "`smartctl -a /dev/nvme0n1` gives the pass/fail summary plus NVMe wear (percentage used), spare capacity and media errors." },
    Term { keys: &["file system", "fs", "kind", "btrfs"], title: "File system",
        b: "The way your computer organises files on its drive. Common ones are btrfs, ext4 and xfs; btrfs can keep snapshots and share free space between its subvolumes.",
        i: "Snapshots and subvolumes (btrfs) take no space until files change, then they hold the old data, so deleting a file may not free space while a snapshot still points to it.",
        a: "Subvolumes of one btrfs filesystem draw from one pool; `btrfs filesystem usage /` shows allocated vs used. ext4 and xfs have no snapshots of their own." },
    Term { keys: &["tcp", "udp", "proto", "protocol"], title: "TCP and UDP",
        b: "Two ways programs talk over a network. TCP is careful and reliable (web pages, email); UDP is fast and loose (video calls, games).",
        i: "TCP provides ordered, retransmitted delivery with connection states. UDP is connectionless datagrams.",
        a: "TCP states from `ss`: LISTEN, SYN-SENT, ESTAB, CLOSE-WAIT, TIME-WAIT. UDP sockets have no state." },
    Term { keys: &["listen", "listeners", "wildcard listeners", "sockets"], title: "Listening ports",
        b: "A program 'listening' keeps a door open waiting for other devices to connect to it. Normal for sharing and developer tools.",
        i: "A listening socket accepts incoming connections. Ones bound to all interfaces are reachable from your local network.",
        a: "Bind address * or 0.0.0.0 exposes the service on every interface; 127.0.0.1 is local only. The firewall (firewalld, nftables) filters what the network can reach." },
    Term { keys: &["established"], title: "Established connection",
        b: "An open, active conversation between a program on your computer and another computer.",
        i: "A TCP connection that completed its handshake and is currently open.",
        a: "State ESTABLISHED: three-way handshake complete, both directions open." },
    Term { keys: &["port", "service"], title: "Port",
        b: "Like an apartment number: it tells the computer which program should receive incoming data. 443 is secure websites.",
        i: "A number from 0-65535 identifying a service on a host. Well-known ports include 443 (HTTPS), 53 (DNS) and 22 (SSH).",
        a: "Ports below 1024 are privileged on Unix. Ephemeral ports (49152+) are assigned to outgoing connections." },
    Term { keys: &["mac", "mac address"], title: "MAC address",
        b: "A unique ID for your network hardware, like a serial number for your Wi-Fi chip.",
        i: "A hardware address used on the local network. The system may randomise it per Wi-Fi network for privacy.",
        a: "48-bit link-layer address. Private Wi-Fi addresses set the locally administered bit." },
    Term { keys: &["rx", "tx", "rx/s", "tx/s", "receive (rx)", "transmit (tx)", "download", "upload", "down", "up", "rx total", "tx total", "bit/s", "mbit/s"], title: "Download, upload and units",
        b: "Download is data coming to your computer; upload is data going out. Internet speeds are quoted in bits (Mbit/s); file sizes in bytes. 8 bits = 1 byte.",
        i: "RX is received and TX is transmitted. To convert Mbit/s to MB/s, divide by 8.",
        a: "Rates are deltas of the interface byte counters (/sys/class/net/*/statistics) per second, so they include headers and retransmits." },
    Term { keys: &["throttling", "cpu speed limit", "thermal", "thermal state", "heat"], title: "Thermal throttling",
        b: "When the computer gets too hot it slows itself down to cool off. It protects the hardware and makes everything feel slower until it cools.",
        i: "The system caps CPU speed when temperature or power limits are reached. 100% means no restriction.",
        a: "Clock cap from cpufreq (scaling_max_freq vs cpuinfo_max_freq) and the thermal_throttle counters under /sys/devices/system/cpu/cpu*/thermal_throttle. Temperatures come from hwmon and need no privilege." },
    Term { keys: &["cycle count", "charge cycles", "cycles"], title: "Battery cycle count",
        b: "How many times the battery has been fully used. Each full discharge-and-recharge counts as one; batteries wear slowly with every cycle.",
        i: "One cycle is 100% of capacity used, not necessarily at once. Laptops are rated for about 1000 cycles.",
        a: "/sys/class/power_supply/BAT*/cycle_count; the rated number of cycles is model specific (300-1000)." },
    Term { keys: &["maximum capacity", "max capacity", "capacity"], title: "Battery capacity",
        b: "How much charge the battery holds now compared to when it was new. 90% means it lasts 10% less than originally.",
        i: "Maximum capacity relative to design capacity. Below 80% most makers consider the battery worn.",
        a: "energy_full / energy_full_design (or charge_full / charge_full_design) from /sys/class/power_supply/BAT*." },
    Term { keys: &["uptime", "switched on", "boot time"], title: "Uptime",
        b: "How long your computer has been on since the last restart. A restart now and then clears small glitches.",
        i: "Time since boot. Long uptimes accumulate pending updates and slow memory leaks.",
        a: "/proc/uptime; time spent suspended is not counted." },
    Term { keys: &["health score", "score"], title: "Health score",
        b: "A single number from 0 to 100 summarising all checks. 90+ is great; below 55 means something needs attention.",
        i: "Starts at 100 and subtracts points for each finding: problems -22, attention -10, notes -3.",
        a: "Deterministic weighting of check severities (see diagnostics::score). Thresholds are adjustable in the Advanced console." },
    Term { keys: &["energy impact", "energy", "battery use", "power"], title: "Energy impact",
        b: "A score for how much battery an app is using. Higher means it drains the battery faster.",
        i: "Linux does not report energy use per program. The whole computer's draw in watts is shown on Performance → Power & heat.",
        a: "The kernel exposes only whole-battery power (power_supply power_now) and, to administrators, the processor package (RAPL). Per-process watts do not exist." },
    Term { keys: &["duplicate", "duplicates", "duplicate files"], title: "Duplicate files",
        b: "Exact copies of the same file stored in more than one place. Keeping one and moving the others to the Trash frees space without losing anything.",
        i: "Files with identical size and content. Nemo Monitor groups by size, then compares fingerprints of the contents.",
        a: "Candidates are grouped by size, then partial hash (head/tail 64 KiB), then full-content 128-bit hash. Hard links share data and are not real duplicates." },
    Term { keys: &["cache", "caches"], title: "Cache",
        b: "Temporary files apps keep to work faster. They can be removed safely; apps rebuild them as needed (the first start afterwards may be slower).",
        i: "Cached data that can be regenerated. Clearing caches frees space at the cost of a slower next launch.",
        a: "~/.cache/<app> is by convention safe to purge while the app is closed (XDG_CACHE_HOME)." },
    Term { keys: &["trash", "move to trash"], title: "Move to Trash",
        b: "Nemo Monitor never deletes anything permanently. Items go to the Trash where you can still get them back until you empty it.",
        i: "Items are moved to ~/.local/share/Trash. Restore them from the file manager's Trash, or drag them out.",
        a: "Implemented as a move into ~/.local/share/Trash/files with a .trashinfo record (freedesktop.org Trash spec); cross-volume moves fail instead of copying." },
    Term { keys: &["oom", "memory kill", "out of memory", "oom kill"], title: "Out-of-memory kill",
        b: "When memory runs out, the system closes some apps by force to protect itself. The history records which ones.",
        i: "The kernel's OOM killer (or systemd-oomd) ends the process that frees the most memory for the least loss.",
        a: "Found in the journal as 'Out of memory: Killed process …' (kernel) or 'systemd-oomd … killed'; `vm.oom_kill` in /proc/vmstat counts them." },
    Term { keys: &["kernel panic", "panic"], title: "Kernel panic",
        b: "A serious crash of the whole system: the computer freezes or restarts by itself. The log of the previous start may explain what failed.",
        i: "The kernel hit an unrecoverable error. Causes include faulty drivers, hardware faults, overheating or a watchdog timeout.",
        a: "`journalctl -b -1 -k` shows the kernel log of the previous boot, including 'Kernel panic - not syncing' or machine-check lines; pstore (/sys/fs/pstore) may hold the last messages." },
];

pub fn find(label: &str) -> Option<&'static Term> {
    let l = label.trim().trim_end_matches(':').to_lowercase();
    if l.is_empty() {
        return None;
    }
    TERMS.iter().find(|t| t.keys.iter().any(|k| *k == l))
}

const KEY: &str = "tasklens_glossary_open";

pub fn open(ctx: &egui::Context, title: &'static str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(KEY), title));
}

/// Floating "what is this?" window. Call once per frame.
pub fn window(ctx: &egui::Context, level: Level) {
    let Some(title) = ctx.data(|d| d.get_temp::<&'static str>(egui::Id::new(KEY))) else { return };
    let Some(t) = TERMS.iter().find(|t| t.title == title) else { return };
    let mut open = true;
    egui::Window::new(RichText::new(t.title).strong())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::RIGHT_BOTTOM, [-24.0, -44.0])
        .default_width(380.0)
        .show(ctx, |ui| {
            ui.set_width(380.0);
            crate::widgets::pill(ui, level.name(), level_color(level));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(level.pick(t.b, t.i, t.a)).size(14.5)).wrap());
            if level != Level::Beginner {
                ui.add_space(8.0);
                ui.label(RichText::new(crate::i18n::tr("In plain words")).size(11.0).color(c_dim()).strong());
                ui.add(egui::Label::new(RichText::new(t.b).color(c_dim())).wrap());
            }
            if level != Level::Advanced {
                ui.add_space(8.0);
                ui.label(RichText::new(crate::i18n::tr("Going deeper")).size(11.0).color(c_dim()).strong());
                ui.add(egui::Label::new(RichText::new(if level == Level::Beginner { t.i } else { t.a }).color(c_dim())).wrap());
            }
        });
    if !open {
        ctx.data_mut(|d| d.remove::<&'static str>(egui::Id::new(KEY)));
    }
}
