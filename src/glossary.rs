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
        a: "Utilisation = non-idle time / wall time per logical core, sampled each second from host_processor_info. Per-process CPU% is relative to ONE core, so it can exceed 100 on multi-core machines." },
    Term { keys: &["cores", "logical cores", "topology", "physical cores"], title: "Cores",
        b: "A core is one 'worker' inside the processor. More cores means more things can happen at the same moment.",
        i: "Logical cores are what the OS schedules onto; physical cores are the real silicon units. Apple Silicon mixes fast performance cores with power-saving efficiency cores.",
        a: "hw.physicalcpu vs hw.logicalcpu; Apple Silicon exposes hw.perflevel0 (P cores) and hw.perflevel1 (E cores). The scheduler biases background QoS classes onto E cores." },
    Term { keys: &["load average", "load", "load 1 / 5 / 15", "load 1/5/15", "load / core", "per-core load", "load average (1 min)"], title: "Load average",
        b: "How many programs are waiting in line for the processor. Low means no queue; high means things have to wait their turn.",
        i: "The average number of tasks that were running or waiting for a core over 1, 5 and 15 minutes. Compare it with your core count: above it means queueing.",
        a: "Exponentially damped moving average of the run-queue length (runnable plus uninterruptible threads), from getloadavg(3). Divide by logical cores for a saturation ratio." },
    Term { keys: &["memory", "ram", "memory (ram)", "ram in use", "used", "ram used", "memory in use"], title: "Memory (RAM)",
        b: "Memory is your computer's desk: the more space, the more things it can keep in front of it. A full desk is normal; the system fills it on purpose to work faster.",
        i: "RAM holds the data of running programs. The system keeps recently used data cached and compresses idle memory before using swap. What matters is whether swap grows and the system feels slow.",
        a: "'Used' here is total minus available (free + reclaimable inactive/file-backed), so it overstates pressure relative to Activity Monitor's pressure graph, which is based on compressor and swap activity." },
    Term { keys: &["swap", "swap used", "swap used / total", "swapins", "swapouts"], title: "Swap",
        b: "When the desk is full, your computer puts some things in a drawer on the drive. That works but is slower, so heavy swapping makes everything feel sluggish.",
        i: "Swap is drive space used as overflow when RAM is full. A little is fine; lots that keeps growing means you need to quit apps or add memory.",
        a: "Dynamic swapfiles under /System/Volumes/VM. Occupancy alone is not pressure: cold pages may be parked early. Watch the swapout rate in vm_stat." },
    Term { keys: &["compressed", "compressed memory", "compressor"], title: "Compressed memory",
        b: "Before using the slow drive, the system squeezes idle memory into a smaller space, like vacuum-packing clothes.",
        i: "The memory compressor shrinks idle pages in RAM (typically 2-3x) so fewer pages need to go to swap.",
        a: "WKdm/LZ4 compressed pages held in the compressor pool ('Pages occupied by compressor'). Growth followed by swapouts is the true pressure signature." },
    Term { keys: &["wired", "active", "inactive", "speculative", "file-backed", "anonymous", "free"], title: "Memory page states",
        b: "The system sorts memory into groups: pinned for the system (wired), in use (active), recently used and reusable (inactive) and empty (free).",
        i: "Wired memory cannot be moved to disk; active is in use; inactive is cached and can be reclaimed instantly; free is unused. Inactive is not wasted.",
        a: "Counters from host_statistics64 (vm_statistics64): wire_count, active_count, inactive_count, speculative_count, free_count, compressor_page_count; external_page_count = file-backed, internal = anonymous." },
    Term { keys: &["rss", "resident", "resident memory", "memory use"], title: "Resident memory (RSS)",
        b: "How much real memory a program is holding right now.",
        i: "Resident set size: the part of a process's memory actually in RAM at this moment.",
        a: "proc_pidinfo pti_resident_size. Shared pages (frameworks) are counted in every process that maps them, so RSS values do not sum to total RAM." },
    Term { keys: &["virtual", "virt", "virtual memory", "virt / rss"], title: "Virtual memory",
        b: "A promise of space a program has reserved. It is usually far bigger than what it really uses, so the big number is normal and nothing to worry about.",
        i: "The address space a process has reserved. Most of it is never backed by real memory.",
        a: "pti_virtual_size: total mapped address space including shared cache and reserved ranges (hundreds of GB on arm64 is normal)." },
    Term { keys: &["pid", "ppid", "process id"], title: "PID / PPID",
        b: "Every running program gets a number so the computer can tell them apart. PPID is the number of the program that started it.",
        i: "PID is the process ID. PPID is the parent's PID, i.e. who launched it. launchd is PID 1.",
        a: "Process identifiers are recycled from a wrapping counter. A process whose parent exits is re-parented to launchd (PID 1)." },
    Term { keys: &["thr", "threads", "thread"], title: "Threads",
        b: "A program can do several things at once by splitting its work into threads, like a kitchen with several cooks.",
        i: "Threads are independent flows of execution inside a process that share its memory.",
        a: "Mach threads per task (ps -M). Many idle threads are normal for GUI apps using libdispatch worker pools." },
    Term { keys: &["nice", "nice / priority", "nice / priority"], title: "Nice value",
        b: "How politely a program shares the processor. Higher 'nice' means it lets others go first.",
        i: "Scheduling niceness from -20 (highest priority) to 20 (lowest). Background jobs usually have a positive value.",
        a: "BSD nice value mapped into the computerh scheduler's base priority; the system also applies QoS classes that matter more than nice for apps." },
    Term { keys: &["cpu time"], title: "CPU time",
        b: "The total time a program has spent actually thinking since it started.",
        i: "Cumulative processor time consumed by a process (user + system).",
        a: "ps TIME: sum of user and system time across threads. Long-lived daemons accumulate hours legitimately." },
    Term { keys: &["state"], title: "Process state",
        b: "What a program is doing right now: running, sleeping while it waits, or finished but not cleaned up (zombie).",
        i: "R = running, S = sleeping, I = idle, T = stopped, Z = zombie.",
        a: "BSD process state letters. Z processes have exited but their parent has not reaped them with wait(2)." },
    Term { keys: &["zombie", "zombie processes"], title: "Zombie process",
        b: "A finished program that was never fully tidied away. It uses no resources and disappears on restart.",
        i: "A process that has exited but whose parent has not collected its exit status.",
        a: "Entry remains in the process table until the parent calls wait(2) or exits, after which launchd reaps it." },
    Term { keys: &["kernel", "kernel_task"], title: "Kernel",
        b: "The core of the operating system. It manages hardware and shares resources between programs. High 'kernel_task' usually means your computer is cooling down on purpose.",
        i: "The kernel (XNU) schedules processes, manages memory and drivers. kernel_task CPU often reflects thermal management.",
        a: "XNU = Mach + BSD + IOKit. kernel_task's CPU time includes idle injection used for thermal throttling and driver work." },
    Term { keys: &["launchd", "runatload", "keepalive", "load", "keep"], title: "launchd",
        b: "The first program the system starts. It launches and watches over background helpers, restarting them if they stop.",
        i: "launchd is PID 1. RunAtLoad starts a job at login/boot; KeepAlive restarts it whenever it exits.",
        a: "Jobs are defined by plists in LaunchAgents/LaunchDaemons. KeepAlive may be a bool or a dictionary of conditions (SuccessfulExit, NetworkState, PathState)." },
    Term { keys: &["smart", "s.m.a.r.t.", "s.m.a.r.t. status", "drive health", "health"], title: "S.M.A.R.T.",
        b: "A built-in self-check that drives run on themselves. 'Verified' means the drive reports no signs of failing soon.",
        i: "Self-Monitoring, Analysis and Reporting Technology. The system only reports a pass/fail summary, not detailed wear numbers.",
        a: "diskutil SMARTStatus is a threshold-based summary. NVMe wear (percentage used), spare capacity and media errors need smartctl (smartmontools)." },
    Term { keys: &["apfs", "file system", "fs", "kind"], title: "APFS (file system)",
        b: "The way your computer organises files on its drive. APFS is Apple's modern system and shares free space between all its volumes.",
        i: "Apple File System: snapshots, clones and space sharing across volumes in one container.",
        a: "Volumes in an APFS container draw from a common pool. Local snapshots and purgeable caches are reclaimed on demand and not counted as free space." },
    Term { keys: &["tcp", "udp", "proto", "protocol"], title: "TCP and UDP",
        b: "Two ways programs talk over a network. TCP is careful and reliable (web pages, email); UDP is fast and loose (video calls, games).",
        i: "TCP provides ordered, retransmitted delivery with connection states. UDP is connectionless datagrams.",
        a: "TCP states from lsof: LISTEN, SYN_SENT, ESTABLISHED, CLOSE_WAIT, TIME_WAIT. UDP sockets have no state." },
    Term { keys: &["listen", "listeners", "wildcard listeners", "sockets"], title: "Listening ports",
        b: "A program 'listening' keeps a door open waiting for other devices to connect to it. Normal for sharing and developer tools.",
        i: "A listening socket accepts incoming connections. Ones bound to all interfaces are reachable from your local network.",
        a: "Bind address * or 0.0.0.0 exposes the service on every interface; 127.0.0.1 is local only. The application firewall can filter inbound connections per app." },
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
        a: "Rates are deltas of interface byte counters (getifaddrs) per second, so they include headers and retransmits." },
    Term { keys: &["throttling", "cpu speed limit", "thermal", "thermal state", "heat"], title: "Thermal throttling",
        b: "When the computer gets too hot it slows itself down to cool off. It protects the hardware and makes everything feel slower until it cools.",
        i: "The system caps CPU speed when temperature or power limits are reached. 100% means no restriction.",
        a: "pmset -g therm CPU_Speed_Limit; kernel_task injects idle time proportional to the limit. Per-sensor temperatures need powermetrics (root)." },
    Term { keys: &["cycle count", "charge cycles", "cycles"], title: "Battery cycle count",
        b: "How many times the battery has been fully used. Each full discharge-and-recharge counts as one; batteries wear slowly with every cycle.",
        i: "One cycle is 100% of capacity used, not necessarily at once. Laptops are rated for about 1000 cycles.",
        a: "AppleSmartBattery CycleCount; design cycle count is model specific (500-1000)." },
    Term { keys: &["maximum capacity", "max capacity", "capacity"], title: "Battery capacity",
        b: "How much charge the battery holds now compared to when it was new. 90% means it lasts 10% less than originally.",
        i: "Maximum capacity relative to design capacity. Below 80% Apple considers the battery worn.",
        a: "AppleRawMaxCapacity / DesignCapacity as reported by system_profiler SPPowerDataType." },
    Term { keys: &["uptime", "switched on", "boot time"], title: "Uptime",
        b: "How long your computer has been on since the last restart. A restart now and then clears small glitches.",
        i: "Time since boot. Long uptimes accumulate pending updates and slow memory leaks.",
        a: "kern.boottime; sleep time counts as uptime on this system." },
    Term { keys: &["health score", "score"], title: "Health score",
        b: "A single number from 0 to 100 summarising all checks. 90+ is great; below 55 means something needs attention.",
        i: "Starts at 100 and subtracts points for each finding: problems -22, attention -10, notes -3.",
        a: "Deterministic weighting of check severities (see diagnostics::score). Thresholds are adjustable in the Advanced console." },
    Term { keys: &["energy impact", "energy", "battery use", "power"], title: "Energy impact",
        b: "A score for how much battery an app is using. Higher means it drains the battery faster.",
        i: "A relative figure combining CPU, GPU, wakeups and I/O that the system shows as 'Energy Impact'. It is a score, not milliwatts.",
        a: "Derived from top's POWER column (coalition energy estimate). Nemo Monitor integrates it over time to rank apps by share of consumption." },
    Term { keys: &["duplicate", "duplicates", "duplicate files"], title: "Duplicate files",
        b: "Exact copies of the same file stored in more than one place. Keeping one and moving the others to the Trash frees space without losing anything.",
        i: "Files with identical size and content. Nemo Monitor groups by size, then compares fingerprints of the contents.",
        a: "Candidates are grouped by size, then partial hash (head/tail 64 KiB), then full-content 128-bit hash. Hard links share data and are not real duplicates." },
    Term { keys: &["cache", "caches"], title: "Cache",
        b: "Temporary files apps keep to work faster. They can be removed safely; apps rebuild them as needed (the first start afterwards may be slower).",
        i: "Cached data that can be regenerated. Clearing caches frees space at the cost of a slower next launch.",
        a: "~/Library/Caches/<bundle id> is by convention safe to purge while the app is closed." },
    Term { keys: &["trash", "move to trash"], title: "Move to Trash",
        b: "Nemo Monitor never deletes anything permanently. Items go to the Trash where you can still get them back until you empty it.",
        i: "Items are moved to ~/.Trash. Use Finder's Put Back or drag them out to restore.",
        a: "Implemented as rename(2) into ~/.Trash with collision-safe names; cross-volume moves fail instead of copying." },
    Term { keys: &["jetsam", "memory kill"], title: "Jetsam (memory kill)",
        b: "When memory runs out, the system closes some apps by force to protect the system. A Jetsam report records which ones.",
        i: "The kernel's memory-pressure killer. It terminates processes by priority and size.",
        a: "JetsamEvent-*.ips lists per-process resident pages and the termination reason (per-process-limit, vm-pageshortage, ...)." },
    Term { keys: &["kernel panic", "panic"], title: "Kernel panic",
        b: "A serious crash of the whole system (the computer restarts and shows 'your computer restarted because of a problem'). The panic report explains what failed.",
        i: "The kernel hit an unrecoverable error. Causes include faulty drivers, hardware faults, overheating or a watchdog timeout.",
        a: "Panic reports (.ips bug_type 210) contain the panic string, backtrace and loaded kexts. 'no successful checkins from X' means a userspace watchdog timed out." },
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
                ui.label(RichText::new("In plain words").size(11.0).color(c_dim()).strong());
                ui.add(egui::Label::new(RichText::new(t.b).color(c_dim())).wrap());
            }
            if level != Level::Advanced {
                ui.add_space(8.0);
                ui.label(RichText::new("Going deeper").size(11.0).color(c_dim()).strong());
                ui.add(egui::Label::new(RichText::new(if level == Level::Beginner { t.i } else { t.a }).color(c_dim())).wrap());
            }
        });
    if !open {
        ctx.data_mut(|d| d.remove::<&'static str>(egui::Id::new(KEY)));
    }
}
