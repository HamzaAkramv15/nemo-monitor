//! What processes and startup items *are*, written for three audiences.

use crate::data::ProcInfo;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Safety {
    /// Quitting it would crash or log you out. Never end it by hand.
    Never,
    /// macOS restarts it on its own; quitting is harmless but pointless or briefly disruptive.
    Restarts,
    /// A normal app or helper: safe to quit (unsaved work may be lost).
    Yes,
    /// We do not know it well enough to say.
    Unknown,
}

impl Safety {
    pub fn label(self) -> &'static str {
        match self {
            Safety::Never => "Do not quit",
            Safety::Restarts => "Restarts itself",
            Safety::Yes => "Safe to quit",
            Safety::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    System,
    App,
    Helper,
    Background,
    Terminal,
    Unknown,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::System => "The system system",
            Kind::App => "App",
            Kind::Helper => "App helper",
            Kind::Background => "Background service",
            Kind::Terminal => "Command line",
            Kind::Unknown => "Unknown",
        }
    }
}

pub struct Info {
    pub title: String,
    pub kind: Kind,
    pub safety: Safety,
    pub beginner: String,
    pub intermediate: String,
    pub advanced: String,
}

struct Known {
    name: &'static str,
    title: &'static str,
    kind: Kind,
    safety: Safety,
    b: &'static str,
    i: &'static str,
    a: &'static str,
}

const K: &[Known] = &[
    Known { name: "kernel_task", title: "The system kernel", kind: Kind::System, safety: Safety::Never,
        b: "The heart of the system. It also slows your computer down on purpose when it gets too hot, so a high number here usually means 'cooling down', not 'broken'.",
        i: "The kernel's own process (PID 0). It runs drivers and memory management. High CPU here is typically thermal management: the system occupies CPU time to keep the chip from overheating.",
        a: "Mach/XNU kernel task. Its CPU time includes thermal throttling (the kernel injects idle cycles), kext/driver work and IOKit. Check `pmset -g therm` for CPU_Speed_Limit." },
    Known { name: "launchd", title: "launchd (the starter)", kind: Kind::System, safety: Safety::Never,
        b: "The very first program the system starts. It launches and watches over almost everything else. Without it the computer cannot work.",
        i: "PID 1. Starts, supervises and restarts daemons and agents defined in launchd property lists.",
        a: "The init/service manager (PID 1). Parent of every orphaned process; reads /System/Library/Launch*, /Library/Launch* and ~/Library/LaunchAgents." },
    Known { name: "WindowServer", title: "Window Server", kind: Kind::System, safety: Safety::Never,
        b: "Draws everything you see on screen: windows, menus, the mouse. Quitting it logs you out immediately.",
        i: "Composites every app's window onto the display. CPU grows with more monitors, animations and transparency.",
        a: "Quartz Compositor. Talks to the GPU via Metal; load scales with display count/refresh rate and screen recording or transparency effects." },
    Known { name: "loginwindow", title: "Login window", kind: Kind::System, safety: Safety::Never,
        b: "Manages your login session: it's what shows 'Quit all apps and log out'.",
        i: "Owns the user session; launches login items and handles logout/shutdown prompts.",
        a: "Session leader for the GUI session; mediates Apple Events for quit/logout and restores apps after login." },
    Known { name: "Finder", title: "Finder", kind: Kind::System, safety: Safety::Restarts,
        b: "The program that shows your files and the desktop. If you quit it, the system reopens it right away.",
        i: "The file manager and desktop. Relaunched automatically by launchd when it exits.",
        a: "com.apple.finder, KeepAlive via launchd. Heavy CPU often indicates a slow network volume or huge folder indexing." },
    Known { name: "Dock", title: "Dock", kind: Kind::System, safety: Safety::Restarts,
        b: "The row of app icons at the bottom of the screen. It reloads itself if you quit it.",
        i: "Dock and Mission Control host. Restarts automatically.",
        a: "com.apple.dock; also hosts Mission Control, Launchpad and hot corners. KeepAlive." },
    Known { name: "mds", title: "Spotlight index service", kind: Kind::Background, safety: Safety::Restarts,
        b: "Spotlight's librarian. It keeps a list of your files so searches are instant. It works hard after big changes, then calms down.",
        i: "Metadata server. Coordinates indexing for Spotlight; spikes after OS updates or copying many files.",
        a: "Spotlight metadata server (mds) dispatches to mdworker processes and mds_stores for the index at /System/Volumes/Data/.Spotlight-V100." },
    Known { name: "mds_stores", title: "Spotlight index storage", kind: Kind::Background, safety: Safety::Restarts,
        b: "Stores Spotlight's file index. Busy for a while after you add lots of files.",
        i: "Writes and queries the Spotlight database. High disk and CPU use is normal during reindexing.",
        a: "Owns the Spotlight store; rebuild with `sudo mdutil -E /` if corrupted." },
    Known { name: "mdworker_shared", title: "Spotlight file reader", kind: Kind::Background, safety: Safety::Restarts,
        b: "A small helper that reads your files so Spotlight can index them. Many copies running at once is normal.",
        i: "Sandboxed importer that extracts text and metadata from files for mds.",
        a: "Spawned per-importer by mds; sandboxed workers using Spotlight importer plug-ins (.mdimporter)." },
    Known { name: "mdworker", title: "Spotlight file reader", kind: Kind::Background, safety: Safety::Restarts,
        b: "A helper that reads your files so Spotlight can index them.",
        i: "Spotlight importer worker.",
        a: "Legacy name of mdworker_shared importer workers." },
    Known { name: "coreaudiod", title: "Core Audio", kind: Kind::System, safety: Safety::Restarts,
        b: "Plays and records all sound on your computer. If sound breaks, quitting it makes the system restart it - a classic fix.",
        i: "The system audio daemon. Mixes app audio and talks to speakers, headphones and microphones.",
        a: "HAL audio server (coreaudiod) mixing client streams to AudioDevices; restarts via launchd." },
    Known { name: "bluetoothd", title: "Bluetooth service", kind: Kind::System, safety: Safety::Restarts,
        b: "Handles Bluetooth: headphones, mice, keyboards. If it acts up, the system restarts it.",
        i: "The Bluetooth daemon. Manages pairing and connections.",
        a: "Bluetooth stack daemon (IOBluetooth); also used by Continuity/AirDrop discovery." },
    Known { name: "WindowManager", title: "Window management", kind: Kind::System, safety: Safety::Restarts,
        b: "Helps with Stage Manager and arranging windows.",
        i: "Implements Stage Manager and window tiling.", a: "com.apple.WindowManager agent." },
    Known { name: "ControlCenter", title: "Control Center", kind: Kind::System, safety: Safety::Restarts,
        b: "The menu bar icons and switches (Wi-Fi, sound, battery). It reloads itself.",
        i: "Hosts menu-bar extras and the Control Center panel.", a: "com.apple.controlcenter agent; hosts Wi-Fi, Bluetooth, Focus and Now Playing extras." },
    Known { name: "NotificationCenter", title: "Notification Center", kind: Kind::System, safety: Safety::Restarts,
        b: "Shows the banners and widgets that pop up. Reloads itself.",
        i: "Delivers notifications and hosts widgets.", a: "usernoted + NotificationCenter agent." },
    Known { name: "cfprefsd", title: "Preferences service", kind: Kind::System, safety: Safety::Never,
        b: "Remembers every app's settings. Apps ask it for their preferences constantly, so there are always a few running.",
        i: "Caches and serves property-list preferences to apps; reads/writes ~/Library/Preferences.",
        a: "CoreFoundation preferences daemon; per-user and per-system instances via XPC." },
    Known { name: "trustd", title: "Certificate checker", kind: Kind::System, safety: Safety::Never,
        b: "Checks that websites and apps are genuine by verifying their digital certificates.",
        i: "Evaluates certificate trust and revocation (OCSP) for TLS and code signing.",
        a: "Trust evaluation daemon; talks to Apple's valid.apple.com and maintains the trust store caches." },
    Known { name: "syspolicyd", title: "Gatekeeper", kind: Kind::System, safety: Safety::Never,
        b: "the system's security guard for downloaded apps. It checks them before they are allowed to open.",
        i: "Enforces Gatekeeper and notarization checks on launch.",
        a: "System policy daemon: notarization ticket and quarantine assessment for first launches." },
    Known { name: "XprotectService", title: "XProtect (built-in antivirus)", kind: Kind::System, safety: Safety::Restarts,
        b: "Apple's built-in malware scanner. It runs quietly in the background.",
        i: "Scans apps against Apple's malware signatures.", a: "XProtect.framework service; signature updates via softwareupdated." },
    Known { name: "logd", title: "System logging", kind: Kind::System, safety: Safety::Never,
        b: "Writes down what the system is doing, like a flight recorder for troubleshooting.",
        i: "The unified logging daemon. Stores log messages that Console shows.", a: "Unified logging (os_log) daemon writing tracev3 files under /var/db/diagnostics." },
    Known { name: "powerd", title: "Power manager", kind: Kind::System, safety: Safety::Never,
        b: "Decides when your computer sleeps and manages battery and power.",
        i: "Handles sleep/wake, assertions and battery state.", a: "Power management daemon; see `pmset -g assertions`." },
    Known { name: "thermalmonitord", title: "Heat monitor", kind: Kind::System, safety: Safety::Never,
        b: "Watches how hot the computer is and asks it to slow down if needed.",
        i: "Thermal monitor feeding the kernel's throttling decisions.", a: "thermalmonitord/ThermalMonitor: reports sensor state to kernel_task's thermal governor." },
    Known { name: "fseventsd", title: "File change watcher", kind: Kind::System, safety: Safety::Never,
        b: "Notices when files change so other programs (like Spotlight and Time Machine) can react.",
        i: "Publishes file-system events.", a: "FSEvents daemon storing event logs in .fseventsd at volume roots." },
    Known { name: "diskarbitrationd", title: "Disk manager", kind: Kind::System, safety: Safety::Never,
        b: "Notices when you plug in or remove a drive and mounts it.", i: "Mounts and unmounts volumes.", a: "DiskArbitration daemon; coordinates mount approval via DADisk callbacks." },
    Known { name: "configd", title: "Network configuration", kind: Kind::System, safety: Safety::Never,
        b: "Keeps track of your Wi-Fi and network settings.", i: "SystemConfiguration daemon: interfaces, DNS, routes, proxies.", a: "configd with SCDynamicStore; publishes State:/Network/* keys." },
    Known { name: "airportd", title: "Wi-Fi service", kind: Kind::System, safety: Safety::Restarts,
        b: "Runs your Wi-Fi connection.", i: "Wi-Fi daemon handling scans, joins and roaming.", a: "airportd/WiFiAgent managing the 802.11 interface via CoreWLAN." },
    Known { name: "sharingd", title: "Sharing service", kind: Kind::System, safety: Safety::Restarts,
        b: "Runs AirDrop, Handoff and other sharing between your Apple devices.", i: "Continuity and sharing daemon.", a: "sharingd: AirDrop, Handoff, Universal Clipboard over AWDL/BLE." },
    Known { name: "rapportd", title: "Device link (Continuity)", kind: Kind::System, safety: Safety::Restarts,
        b: "Lets your computer talk to nearby iPhones and iPads.", i: "Rapport link daemon for Continuity features.", a: "rapportd: peer discovery/pairing transport for Continuity." },
    Known { name: "cloudd", title: "iCloud sync", kind: Kind::Background, safety: Safety::Restarts,
        b: "Syncs your iCloud data. Busy after you change a lot of files.", i: "CloudKit daemon.", a: "cloudd: CloudKit container sync for apps using iCloud." },
    Known { name: "bird", title: "iCloud Drive", kind: Kind::Background, safety: Safety::Restarts,
        b: "Keeps your iCloud Drive files up to date.", i: "iCloud Drive sync daemon.", a: "bird (CloudDocs): syncs ~/Library/Mobile Documents." },
    Known { name: "photoanalysisd", title: "Photos analysis", kind: Kind::Background, safety: Safety::Restarts,
        b: "Photos scans your pictures to find faces and objects. It runs mostly while the computer is plugged in and idle.", i: "Machine-learning analysis for Photos.", a: "photoanalysisd: face/scene/object analysis; throttled on battery." },
    Known { name: "backupd", title: "Time Machine", kind: Kind::Background, safety: Safety::Restarts,
        b: "Makes automatic backups of your files.", i: "Time Machine backup engine.", a: "backupd/backupd-helper writing APFS snapshots to the destination." },
    Known { name: "softwareupdated", title: "Software Update", kind: Kind::Background, safety: Safety::Restarts,
        b: "Checks for and downloads the system updates.", i: "Software update daemon.", a: "softwareupdated: catalog fetch and staged update management." },
    Known { name: "nsurlsessiond", title: "Background downloads", kind: Kind::Background, safety: Safety::Restarts,
        b: "Downloads files for apps in the background.", i: "Runs NSURLSession transfers on behalf of apps.", a: "nsurlsessiond: out-of-process URLSession transfers, uses discretionary scheduling." },
    Known { name: "Safari", title: "Safari", kind: Kind::App, safety: Safety::Yes,
        b: "Apple's web browser. Every open tab uses some memory.", i: "Browser; tabs run in separate WebContent processes.", a: "Safari UI process; page content runs in com.apple.WebKit.WebContent XPC services." },
    Known { name: "Google Chrome", title: "Google Chrome", kind: Kind::App, safety: Safety::Yes,
        b: "A web browser. Each tab and extension runs on its own, which is why you see many 'helper' entries.", i: "Chromium multi-process browser: one process per tab/extension plus GPU and network helpers.", a: "Chromium browser process; renderer, GPU, utility and network service processes are children." },
    Known { name: "Firefox", title: "Firefox", kind: Kind::App, safety: Safety::Yes,
        b: "A web browser.", i: "Multi-process browser.", a: "Gecko parent process with content/GPU/RDD child processes." },
    Known { name: "Terminal", title: "Terminal", kind: Kind::Terminal, safety: Safety::Yes,
        b: "The text-command window.", i: "Terminal emulator.", a: "Terminal.app hosting login shells on ptys." },
    Known { name: "zsh", title: "zsh shell", kind: Kind::Terminal, safety: Safety::Yes,
        b: "The program inside a Terminal window that understands the commands you type.", i: "Default login shell.", a: "zsh interactive/non-interactive shell; parent of commands you run." },
    Known { name: "bash", title: "bash shell", kind: Kind::Terminal, safety: Safety::Yes,
        b: "A program that runs typed commands or scripts.", i: "Bourne-again shell.", a: "bash shell process." },
    Known { name: "Spotify", title: "Spotify", kind: Kind::App, safety: Safety::Yes,
        b: "Music app.", i: "Streaming client (Chromium Embedded Framework UI).", a: "Spotify with CEF helper processes." },
    Known { name: "Slack", title: "Slack", kind: Kind::App, safety: Safety::Yes,
        b: "Chat app.", i: "Electron app.", a: "Electron main process plus renderer/GPU helpers." },
    Known { name: "Claude", title: "Claude", kind: Kind::App, safety: Safety::Yes,
        b: "The Claude app.", i: "Desktop app.", a: "Electron-based desktop client with helper processes." },
    Known { name: "claude", title: "Claude Code", kind: Kind::Terminal, safety: Safety::Yes,
        b: "A command-line coding assistant.", i: "CLI agent process.", a: "Claude Code CLI (Node.js runtime)." },
    Known { name: "Activity Monitor", title: "Activity Monitor", kind: Kind::App, safety: Safety::Yes,
        b: "Apple's own task manager.", i: "Apple's process viewer.", a: "Activity Monitor.app; samples via libproc and sysmond." },
    Known { name: "task_lens", title: "This app (Nemo Monitor)", kind: Kind::App, safety: Safety::Yes,
        b: "That's me! The program you are looking at right now.", i: "This task manager.", a: "task_lens: the Rust/egui process you are inspecting." },
];

pub fn describe(p: &ProcInfo) -> Info {
    let n = p.name.as_str();
    if let Some(k) = K.iter().find(|k| k.name == n) {
        return Info {
            title: k.title.into(),
            kind: k.kind,
            safety: k.safety,
            beginner: k.b.into(),
            intermediate: k.i.into(),
            advanced: k.a.into(),
        };
    }
    let lower = n.to_lowercase();
    let exe = p.exe.as_str();
    if lower.contains("helper") || lower.contains("renderer") || lower.contains("(gpu)") {
        let parent = if p.app != p.name { p.app.clone() } else { "an app".into() };
        return Info {
            title: n.into(),
            kind: Kind::Helper,
            safety: Safety::Yes,
            beginner: format!("A helper that {} started to do part of its work (for example one browser tab or the graphics). Closing the app closes its helpers.", parent),
            intermediate: format!("Helper process of {}. Modern apps split work across helpers for stability and security, so one crashing does not take down the whole app.", parent),
            advanced: format!("Child/XPC helper of {} ({}). Separate address space and sandbox profile; terminate by quitting the parent.", parent, exe),
        };
    }
    if lower.starts_with("com.apple.") || exe.starts_with("/System/") || exe.starts_with("/usr/libexec/") || exe.starts_with("/usr/sbin/") || exe.starts_with("/sbin/") {
        return Info {
            title: n.into(),
            kind: Kind::System,
            safety: if p.user == "root" { Safety::Never } else { Safety::Restarts },
            beginner: "A part of the system that works quietly in the background. You normally never need to touch it.".into(),
            intermediate: "A the system system service installed with the operating system. Apple's daemons are started and restarted by launchd as needed.".into(),
            advanced: format!("System binary at {} (user: {}). Managed by launchd; consult its man page or `launchctl print` for details.", if exe.is_empty() { "(path hidden)" } else { exe }, p.user),
        };
    }
    if exe.contains(".app/") {
        return Info {
            title: p.app.clone(),
            kind: Kind::App,
            safety: Safety::Yes,
            beginner: format!("The app \"{}\". Quit it from its own menu to close it properly.", p.app),
            intermediate: format!("Application bundle {}. Use Cmd+Q in the app to quit cleanly so it can save its work.", p.app),
            advanced: format!("Bundle executable at {}. Mach-O launched via LaunchServices.", exe),
        };
    }
    if exe.starts_with("/Library/") || exe.starts_with("/opt/") || exe.starts_with("/usr/local/") {
        return Info {
            title: n.into(),
            kind: Kind::Background,
            safety: Safety::Unknown,
            beginner: "A program installed by some other software (not by Apple). It probably runs in the background for that software.".into(),
            intermediate: "Third-party background program installed outside the Applications folder, often a helper, agent or developer tool.".into(),
            advanced: format!("Third-party binary at {}. Identify the owning package from its path or `pkgutil --file-info`.", exe),
        };
    }
    Info {
        title: n.into(),
        kind: Kind::Unknown,
        safety: Safety::Unknown,
        beginner: "We don't have a description for this one. It is a program that is running on your computer; the path and who started it are shown below.".into(),
        intermediate: "No built-in description. Check the executable path and owner to tell whether it belongs to an app you installed.".into(),
        advanced: format!("Unrecognised process. Path: {}; command line is shown in the details. Verify its code signature with `codesign -dv`.", if exe.is_empty() { "(not readable)" } else { exe }),
    }
}

/// Who made a launchd item, guessed from its label.
pub fn vendor(label: &str) -> &'static str {
    let l = label.to_lowercase();
    for (prefix, v) in [
        ("com.apple.", "Apple"),
        ("com.google.", "Google"),
        ("com.microsoft.", "Microsoft"),
        ("com.adobe.", "Adobe"),
        ("org.mozilla.", "Mozilla"),
        ("com.docker", "Docker"),
        ("com.spotify.", "Spotify"),
        ("com.dropbox.", "Dropbox"),
        ("com.zoom", "Zoom"),
        ("us.zoom", "Zoom"),
        ("homebrew.", "Homebrew"),
        ("com.jetbrains", "JetBrains"),
        ("com.logitech", "Logitech"),
        ("com.parallels", "Parallels"),
        ("com.vmware", "VMware"),
        ("com.oracle", "Oracle"),
        ("com.anthropic", "Anthropic"),
    ] {
        if l.starts_with(prefix) {
            return v;
        }
    }
    "Other (third party)"
}
