//! What processes and startup items *are*, written for three audiences: a beginner (what it does, can I close it), someone technical (the proper terms), and an
//! expert (the unit, the path, how it is started). Known programs have an entry; anything else is described from where it lives (the system's, an app, a
//! Flatpak, an AppImage, a program installed by hand) and who owns it, so even an unknown process gets an honest, useful answer.

use crate::data::ProcInfo;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Safety {
    /// Quitting it would crash or log you out. Never end it by hand.
    Never,
    /// The system restarts it on its own; quitting is harmless but pointless or briefly disruptive.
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
            Safety::Unknown => "Safety unknown",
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
            Kind::System => "Part of the system",
            Kind::App => "App",
            Kind::Helper => "Helper",
            Kind::Background => "Background service",
            Kind::Terminal => "Command line",
            Kind::Unknown => "Unknown",
        }
    }
}

impl Kind {
    /// a word short enough for a table column (the full label is in the filter chips and the inspector)
    pub fn short(self) -> &'static str {
        match self {
            Kind::System => "System",
            Kind::App => "App",
            Kind::Helper => "Helper",
            Kind::Background => "Service",
            Kind::Terminal => "Command",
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
    Known { name: "systemd", title: "systemd (the starter)", kind: Kind::System, safety: Safety::Never,
        b: "The very first program the system starts. It launches and watches over almost everything else. Without it the computer cannot work. (A second copy runs for your own login, to start your apps and services.)",
        i: "PID 1 (the system manager) or the per-user manager. Starts, supervises and restarts services, sockets and timers defined as units.",
        a: "The init system. PID 1 reads /usr/lib/systemd/system and /etc/systemd/system; `systemd --user` is the per-login manager for ~/.config/systemd/user. Parent of every orphaned process (or subreaper). Inspect with `systemctl status` and `systemd-cgls`." },
    Known { name: "(sd-pam)", title: "Login session helper", kind: Kind::System, safety: Safety::Never,
        b: "A small helper of your login session that cleans up when you log out. It is part of the system and uses next to nothing.", i: "systemd's PAM session helper: it runs the session's close step when the last process of the session ends.", a: "(sd-pam): forked by systemd --user to keep the PAM session open and run pam_close_session at logout." },
    Known { name: "catatonit", title: "Container init", kind: Kind::Background, safety: Safety::Unknown,
        b: "A tiny program that keeps a container (a Podman or Toolbx environment) tidy. It exists because a container is running.", i: "catatonit: PID 1 of a container, which reaps its children and passes signals on.", a: "catatonit (a minimal init for OCI containers, used by Podman): ending it stops the container." },
    Known { name: "fusermount3", title: "File system mount helper", kind: Kind::System, safety: Safety::Restarts,
        b: "A helper that lets a program mount a special file system (a cloud folder, an archive) without administrator rights. It is started when needed.", i: "FUSE's mount helper: a privileged program that attaches a user-space file system.", a: "fusermount3 (setuid): mounts and unmounts FUSE file systems on behalf of an unprivileged process; started by the program that wants the mount." },
    Known { name: "kitten", title: "kitty helper", kind: Kind::Helper, safety: Safety::Yes,
        b: "A helper of the kitty terminal that runs some of its features. It ends with the terminal.", i: "kitty's helper tool (kitten).", a: "kitten: the helper binary kitty uses for its kittens (hints, icat, ssh integration)." },
    Known { name: "systemd-journald", title: "System log", kind: Kind::System, safety: Safety::Never,
        b: "Writes down what the system and its programs are doing, like a flight recorder for troubleshooting.",
        i: "The journal daemon: collects log messages from the kernel, services and programs into one place.", a: "journald: binary journals under /var/log/journal or /run/log/journal; read with `journalctl`." },
    Known { name: "systemd-logind", title: "Login and power manager", kind: Kind::System, safety: Safety::Never,
        b: "Keeps track of who is logged in, and handles the power button, lid and sleep.", i: "Manages user sessions, seats and the power and lid keys.", a: "logind: sessions, seats, inhibitors and the power-key handling; see `loginctl`." },
    Known { name: "systemd-udevd", title: "Device manager", kind: Kind::System, safety: Safety::Never,
        b: "Notices when you plug in a USB stick, a mouse or a screen and sets it up.", i: "The udev daemon: creates device nodes and runs the rules when hardware appears.", a: "udevd with rules from /usr/lib/udev/rules.d and /etc/udev/rules.d; watch with `udevadm monitor`." },
    Known { name: "systemd-resolved", title: "Name lookup (DNS)", kind: Kind::System, safety: Safety::Restarts,
        b: "Turns web addresses like example.org into the numbers computers use.", i: "The local DNS resolver and cache.", a: "systemd-resolved: stub resolver on 127.0.0.53; see `resolvectl status`." },
    Known { name: "systemd-oomd", title: "Out-of-memory guard", kind: Kind::System, safety: Safety::Restarts,
        b: "Ends a runaway program when the computer is about to run out of memory, so the rest keeps working.", i: "Userspace out-of-memory killer driven by memory pressure.", a: "systemd-oomd: acts on cgroups by PSI memory pressure and swap use; see `oomctl`." },
    Known { name: "dbus-broker", title: "Message bus", kind: Kind::System, safety: Safety::Never,
        b: "Lets programs on your computer talk to each other. Quitting it would break your desktop.", i: "The D-Bus message bus (system or session).", a: "dbus-broker (and dbus-broker-launch): the system and session buses; programs find each other by bus name." },
    Known { name: "dbus-daemon", title: "Message bus", kind: Kind::System, safety: Safety::Never,
        b: "Lets programs on your computer talk to each other. Quitting it would break your desktop.", i: "The D-Bus message bus.", a: "The reference D-Bus daemon: the system or session bus." },
    Known { name: "niri", title: "niri (the window manager)", kind: Kind::System, safety: Safety::Never,
        b: "Draws your windows and desktop and handles the keyboard and mouse. Quitting it ends your session.", i: "The Wayland compositor: it owns the screen and every window.", a: "niri, a scrollable-tiling Wayland compositor; talks to the GPU through DRM/KMS and to apps over the Wayland protocol." },
    Known { name: "nemo-shell", title: "Nemo desktop shell", kind: Kind::System, safety: Safety::Restarts,
        b: "The bar, launcher and notifications of your desktop. If it stops, the desktop restarts it.", i: "The Nemo shell: panels, launcher, notifications and settings, drawn in software.", a: "nemo-shell, supervised by its user service; restarted on failure (see Check-up → Desktop)." },
    Known { name: "nemo-agents", title: "Nemo background helpers", kind: Kind::Background, safety: Safety::Restarts,
        b: "Small helpers of the Nemo desktop (permission prompts, disk mounting).", i: "Nemo's polkit agent and automount helper.", a: "nemo-agents: polkit authentication agent and udisks automount." },
    Known { name: "nemo-monitor", title: "This app (Nemo Monitor)", kind: Kind::App, safety: Safety::Yes,
        b: "That's me: the program you are looking at right now.", i: "This system monitor.", a: "nemo-monitor: the egui window, or `--collect` the background recorder." },
    Known { name: "nemo-files", title: "Nemo Files", kind: Kind::App, safety: Safety::Yes, b: "The file manager.", i: "Nemo's file manager and file dialog.", a: "nemo-files." },
    Known { name: "nemo-view", title: "Nemo View", kind: Kind::App, safety: Safety::Yes, b: "The picture viewer.", i: "Nemo's image viewer.", a: "nemo-view." },
    Known { name: "nemo-play", title: "Nemo Play", kind: Kind::App, safety: Safety::Yes, b: "The video player.", i: "Nemo's media player.", a: "nemo-play." },
    Known { name: "Xwayland", title: "X11 compatibility", kind: Kind::System, safety: Safety::Restarts,
        b: "Lets older apps that were made for the X11 display system run on your desktop.", i: "The X11 server that runs inside the Wayland session.", a: "Xwayland / xwayland-satellite: translates X11 clients for the Wayland compositor." },
    Known { name: "xwayland-satellite", title: "X11 compatibility", kind: Kind::System, safety: Safety::Restarts,
        b: "Lets older apps that were made for the X11 display system run on your desktop.", i: "A rootless X11 bridge for Wayland.", a: "xwayland-satellite: starts Xwayland on demand for X11 clients." },
    Known { name: "pipewire", title: "Sound and video", kind: Kind::System, safety: Safety::Restarts,
        b: "Plays and records all sound and screen sharing. If sound breaks, restarting it is a classic fix.", i: "The audio and video routing server.", a: "pipewire: graph-based media server; the pulse and JACK APIs are layered on it." },
    Known { name: "wireplumber", title: "Sound routing", kind: Kind::System, safety: Safety::Restarts,
        b: "Decides which speakers and microphones are used. It restarts itself.", i: "PipeWire's session and policy manager.", a: "wireplumber: Lua/ SPA policy for pipewire nodes and devices." },
    Known { name: "pipewire-pulse", title: "Sound (PulseAudio compatibility)", kind: Kind::System, safety: Safety::Restarts,
        b: "Lets programs that expect the older PulseAudio sound system work.", i: "PulseAudio protocol server on top of PipeWire.", a: "pipewire-pulse." },
    Known { name: "NetworkManager", title: "Network manager", kind: Kind::System, safety: Safety::Restarts,
        b: "Connects you to Wi-Fi and cables. If the network misbehaves, restarting it can help.", i: "Manages network connections, Wi-Fi and VPNs.", a: "NetworkManager: profiles under /etc/NetworkManager; control with `nmcli`." },
    Known { name: "wpa_supplicant", title: "Wi-Fi login", kind: Kind::System, safety: Safety::Restarts,
        b: "Handles the secure login to your Wi-Fi network.", i: "The WPA/WPA2/WPA3 supplicant used by NetworkManager.", a: "wpa_supplicant (or iwd): 802.11 authentication and roaming." },
    Known { name: "bluetoothd", title: "Bluetooth", kind: Kind::System, safety: Safety::Restarts,
        b: "Handles Bluetooth: headphones, mice, keyboards.", i: "The BlueZ daemon: pairing and connections.", a: "bluetoothd (BlueZ); see `bluetoothctl`." },
    Known { name: "polkitd", title: "Permission checker", kind: Kind::System, safety: Safety::Never,
        b: "Decides whether a program may do something that needs your password or an administrator.", i: "The polkit authority.", a: "polkitd: evaluates rules in /usr/share/polkit-1 and /etc/polkit-1." },
    Known { name: "udisksd", title: "Disk mounting", kind: Kind::System, safety: Safety::Restarts,
        b: "Mounts USB sticks and drives when you plug them in.", i: "The udisks daemon.", a: "udisksd: block-device management over D-Bus." },
    Known { name: "upowerd", title: "Battery and power", kind: Kind::System, safety: Safety::Restarts,
        b: "Reports the battery level and whether you are plugged in.", i: "The UPower daemon.", a: "upowerd: battery and AC state from /sys/class/power_supply." },
    Known { name: "power-profiles-daemon", title: "Power mode", kind: Kind::System, safety: Safety::Restarts,
        b: "Switches between power-saver, balanced and performance modes.", i: "Power profiles over D-Bus.", a: "power-profiles-daemon: drives platform_profile and the CPU energy-performance hints." },
    Known { name: "thermald", title: "Heat manager", kind: Kind::System, safety: Safety::Restarts,
        b: "Keeps an Intel computer from getting too hot by slowing it down gently.", i: "The thermal daemon.", a: "thermald: uses DPTF/ACPI zones and cooling devices." },
    Known { name: "irqbalance", title: "Interrupt balancer", kind: Kind::System, safety: Safety::Restarts,
        b: "Spreads the work of hardware across the processor's cores.", i: "Distributes interrupts over CPUs.", a: "irqbalance." },
    Known { name: "chronyd", title: "Clock sync", kind: Kind::System, safety: Safety::Restarts,
        b: "Keeps the computer's clock exactly right using the internet.", i: "NTP client.", a: "chronyd; see `chronyc tracking`." },
    Known { name: "avahi-daemon", title: "Local network discovery", kind: Kind::System, safety: Safety::Restarts,
        b: "Finds printers and other devices on your home network.", i: "mDNS/DNS-SD (zeroconf).", a: "avahi-daemon." },
    Known { name: "firewalld", title: "Firewall", kind: Kind::System, safety: Safety::Restarts,
        b: "Blocks unwanted connections from the network.", i: "The firewall manager.", a: "firewalld over nftables; see `firewall-cmd`." },
    Known { name: "smartd", title: "Drive health watcher", kind: Kind::Background, safety: Safety::Restarts,
        b: "Checks regularly whether your drives are healthy.", i: "S.M.A.R.T. monitoring daemon.", a: "smartd from smartmontools." },
    Known { name: "sshd", title: "Remote login (SSH)", kind: Kind::Background, safety: Safety::Unknown,
        b: "Lets other computers log in to this one over the network. Only needed if you use that.", i: "The OpenSSH server.", a: "sshd; check `ss -tlnp | grep :22`." },
    Known { name: "cupsd", title: "Printing", kind: Kind::Background, safety: Safety::Restarts,
        b: "Handles printers and print jobs.", i: "The CUPS print server.", a: "cupsd." },
    Known { name: "gnome-keyring-daemon", title: "Password keeper", kind: Kind::Background, safety: Safety::Restarts,
        b: "Stores your saved passwords safely and hands them to apps that ask.", i: "The secret service provider.", a: "gnome-keyring-daemon: org.freedesktop.secrets." },
    Known { name: "xdg-desktop-portal", title: "App permissions portal", kind: Kind::System, safety: Safety::Restarts,
        b: "Lets sandboxed apps ask you to pick a file or share your screen.", i: "The desktop portal frontend.", a: "xdg-desktop-portal and its backends." },
    Known { name: "xdg-document-portal", title: "File sharing for sandboxed apps", kind: Kind::System, safety: Safety::Restarts,
        b: "Gives sandboxed apps access to the files you chose.", i: "The document portal (FUSE).", a: "xdg-document-portal." },
    Known { name: "kitty", title: "kitty (terminal)", kind: Kind::App, safety: Safety::Yes, b: "A window for typing commands.", i: "GPU-accelerated terminal emulator.", a: "kitty." },
    Known { name: "alacritty", title: "Alacritty (terminal)", kind: Kind::App, safety: Safety::Yes, b: "A window for typing commands.", i: "Terminal emulator.", a: "alacritty." },
    Known { name: "foot", title: "foot (terminal)", kind: Kind::App, safety: Safety::Yes, b: "A window for typing commands.", i: "Wayland terminal emulator.", a: "foot." },
    Known { name: "bash", title: "bash shell", kind: Kind::Terminal, safety: Safety::Yes,
        b: "The program inside a terminal window that understands the commands you type.", i: "A command interpreter.", a: "bash: parent of the commands you run in that terminal." },
    Known { name: "zsh", title: "zsh shell", kind: Kind::Terminal, safety: Safety::Yes,
        b: "The program inside a terminal window that understands the commands you type.", i: "A command interpreter.", a: "zsh." },
    Known { name: "fish", title: "fish shell", kind: Kind::Terminal, safety: Safety::Yes,
        b: "The program inside a terminal window that understands the commands you type.", i: "A command interpreter.", a: "fish." },
    Known { name: "firefox", title: "Firefox", kind: Kind::App, safety: Safety::Yes,
        b: "A web browser. Every open tab uses some memory.", i: "Multi-process browser: the main process plus one process per group of tabs, and helpers for extensions, graphics and networking.", a: "Gecko parent process with content, GPU, RDD, socket and utility children (shown as 'Isolated Web Co', 'WebExtensions', 'RDD Process', …)." },
    Known { name: "chrome", title: "Google Chrome", kind: Kind::App, safety: Safety::Yes,
        b: "A web browser. Each tab and extension runs on its own, which is why you see many helper entries.", i: "Chromium multi-process browser: one process per tab or extension plus GPU and network helpers.", a: "Chromium browser, renderer, GPU and utility processes." },
    Known { name: "chromium", title: "Chromium", kind: Kind::App, safety: Safety::Yes,
        b: "A web browser. Each tab runs on its own.", i: "Multi-process browser.", a: "Chromium browser, renderer, GPU and utility processes." },
    Known { name: "code", title: "Visual Studio Code", kind: Kind::App, safety: Safety::Yes,
        b: "A code editor. It runs many helper processes (the window, extensions, the search and the language tools).", i: "An Electron app: the main process plus renderer, extension host and tool processes.", a: "VS Code: Electron main, renderer, extensionHost, ptyHost, file watcher and language servers." },
    Known { name: "claude", title: "Claude Code", kind: Kind::Terminal, safety: Safety::Yes,
        b: "A command-line coding assistant.", i: "CLI agent process.", a: "Claude Code CLI (Node.js runtime)." },
    Known { name: "steam", title: "Steam", kind: Kind::App, safety: Safety::Yes, b: "The game store and launcher.", i: "Steam client with CEF helper processes.", a: "steam with steamwebhelper." },
    Known { name: "discord", title: "Discord", kind: Kind::App, safety: Safety::Yes, b: "Chat and voice app.", i: "Electron app.", a: "Electron main, renderer and GPU processes." },
    Known { name: "spotify", title: "Spotify", kind: Kind::App, safety: Safety::Yes, b: "Music app.", i: "Streaming client (Chromium Embedded Framework).", a: "spotify with CEF helper processes." },
    Known { name: "wineserver", title: "Wine (Windows programs)", kind: Kind::Background, safety: Safety::Yes,
        b: "Runs Windows programs on Linux. It stays while a Windows program is open.", i: "The Wine server that coordinates the Windows programs in one prefix.", a: "wineserver: one per Wine prefix; quitting it ends every Windows program in that prefix." },
];

/// does the knowledge base have its own entry for this program (by name), as opposed to a description made up from the path
pub fn is_known(name: &str) -> bool {
    K.iter().any(|k| k.name == name)
}

/// kernel threads and the like: no executable, owned by root, names the kernel gives itself
fn kernel_thread(p: &ProcInfo) -> bool {
    let n = p.name.as_str();
    p.exe.is_empty() && (p.user == "root") && (n.starts_with("kworker") || n.starts_with("ksoftirqd") || n.starts_with("migration") || n.starts_with("rcu_") || n.starts_with("kthreadd") || n.starts_with("irq/") || n.starts_with("cpuhp") || n.starts_with("kswapd") || n.starts_with("jbd2") || n.starts_with("khugepaged") || n.starts_with("watchdog"))
}

pub fn describe(p: &ProcInfo) -> Info {
    let n = p.name.as_str();
    if let Some(k) = K.iter().find(|k| k.name == n) {
        return Info { title: k.title.into(), kind: k.kind, safety: k.safety, beginner: k.b.into(), intermediate: k.i.into(), advanced: k.a.into() };
    }
    let lower = n.to_lowercase();
    let exe = p.exe.as_str();
    if kernel_thread(p) {
        return Info {
            title: n.into(),
            kind: Kind::System,
            safety: Safety::Never,
            beginner: "A job the core of the system does for itself (moving data, handling hardware). It is not a program you can close.".into(),
            intermediate: "A kernel thread: it runs inside the kernel, has no executable, and appears in the list under its own name.".into(),
            advanced: format!("Kernel thread '{n}' (child of kthreadd, PID 2). It cannot be signalled in a useful way; CPU use reflects kernel work (I/O, softirqs, RCU)."),
        };
    }
    // the browser helpers Firefox names itself after what they do
    if ["isolated web co", "isolated servic", "web content", "webextensions", "privileged cont", "rdd process", "socket process", "utility process", "file:// content", "forkserver", "gpu process", "crashhelper"].iter().any(|h| lower.starts_with(h)) {
        let parent = if p.app != p.name { p.app.clone() } else { "the browser".into() };
        return Info {
            title: n.into(),
            kind: Kind::Helper,
            safety: Safety::Yes,
            beginner: format!("A helper of {parent}: it shows some of your open tabs or runs an extension. Closing the browser closes it."),
            intermediate: format!("A browser helper process of {parent}. Tabs and extensions run in separate processes so one that fails does not take everything down."),
            advanced: format!("Content/utility child of {parent} ({exe}). Separate sandbox; end it by closing the tab or quitting the parent."),
        };
    }
    if lower.contains("helper") || lower.contains("renderer") || lower.contains("(gpu)") || lower.contains("zygote") {
        let parent = if p.app != p.name { p.app.clone() } else { "an app".into() };
        return Info {
            title: n.into(),
            kind: Kind::Helper,
            safety: Safety::Yes,
            beginner: format!("A helper that {parent} started to do part of its work (for example one browser tab or the graphics). Closing the app closes its helpers."),
            intermediate: format!("Helper process of {parent}. Modern apps split work across helpers for stability and security, so one crashing does not take down the whole app."),
            advanced: format!("Child helper of {parent} ({exe}). Separate address space and sandbox profile; terminate by quitting the parent."),
        };
    }
    if exe.starts_with("/usr/lib/systemd/") || exe.starts_with("/usr/libexec/") || exe.starts_with("/usr/sbin/") || exe.starts_with("/sbin/") || exe.starts_with("/usr/lib/polkit") {
        return Info {
            title: n.into(),
            kind: Kind::System,
            safety: if p.user == "root" { Safety::Never } else { Safety::Restarts },
            beginner: "A part of the system that works quietly in the background. You normally never need to touch it.".into(),
            intermediate: "A system service installed with the operating system. Services are started and restarted by systemd as needed.".into(),
            advanced: format!("System binary at {} (user: {}). Find its unit with `systemctl status {}`; `man {}` may exist.", if exe.is_empty() { "(path hidden)" } else { exe }, p.user, p.pid, n),
        };
    }
    if exe.starts_with("/app/") || exe.contains("/flatpak/") {
        return Info {
            title: p.app.clone(),
            kind: Kind::App,
            safety: Safety::Yes,
            beginner: format!("The app \"{}\", installed as a Flatpak. Quit it from its own menu to close it properly.", p.app),
            intermediate: format!("A Flatpak application ({}). It runs in a sandbox; quit it from its menu so it can save its work.", p.app),
            advanced: format!("Flatpak process at {exe}. Sandboxed with bubblewrap; `flatpak ps` lists running instances."),
        };
    }
    if exe.starts_with("/snap/") {
        return Info {
            title: p.app.clone(),
            kind: Kind::App,
            safety: Safety::Yes,
            beginner: format!("The app \"{}\", installed as a Snap. Quit it from its own menu.", p.app),
            intermediate: format!("A Snap application ({}), confined by AppArmor and a mount namespace.", p.app),
            advanced: format!("Snap process at {exe}; `snap list` and `snap services` show it."),
        };
    }
    if exe.contains(".AppImage") || exe.contains("/.mount_") {
        return Info {
            title: p.app.clone(),
            kind: Kind::App,
            safety: Safety::Yes,
            beginner: format!("The app \"{}\", run from a single downloaded file. Quit it from its own menu.", p.app),
            intermediate: format!("An AppImage ({}): the program is unpacked into a temporary mount while it runs.", p.app),
            advanced: format!("AppImage process at {exe} (FUSE mount under /tmp)."),
        };
    }
    if exe.starts_with("/opt/") || exe.starts_with("/usr/local/") || exe.contains("/.local/") || exe.contains("/.cargo/") {
        return Info {
            title: n.into(),
            kind: Kind::Background,
            safety: Safety::Unknown,
            beginner: "A program that was installed by hand or by some other software (not by your system's package manager). It probably runs for that software.".into(),
            intermediate: "A program installed outside the system's own folders (/opt, /usr/local or your home folder): often an app, a helper or a developer tool.".into(),
            advanced: format!("Binary at {exe}. Identify its owner from the path, or ask the package manager with `rpm -qf {exe}` / `dpkg -S {exe}` / `pacman -Qo {exe}`."),
        };
    }
    if exe.starts_with("/usr/bin/") || exe.starts_with("/bin/") {
        return Info {
            title: n.into(),
            kind: Kind::App,
            safety: Safety::Yes,
            beginner: format!("The program \"{n}\", installed with your system. If you did not start it yourself it may be a helper of something you use."),
            intermediate: format!("A program from the system's package manager ({exe}). Check the owner and command line to see who started it."),
            advanced: format!("Packaged binary at {exe} (user {}). `rpm -qf {exe}` (or dpkg/pacman) names the package.", p.user),
        };
    }
    Info {
        title: n.into(),
        kind: Kind::Unknown,
        safety: Safety::Unknown,
        beginner: "We don't have a description for this one. It is a program that is running on your computer; the path and who started it are shown below.".into(),
        intermediate: "No built-in description. Check the executable path and owner to tell whether it belongs to an app you installed.".into(),
        advanced: format!("Unrecognised process. Path: {}; the command line is shown in the details. See what it has open with `lsof -p {}` and where it came from with `readlink /proc/{}/exe`.", if exe.is_empty() { "(not readable)" } else { exe }, p.pid, p.pid),
    }
}

/// Who made a startup item, guessed from a reverse-domain label (only used where items are named that way; Linux items are sorted by `linux::start_kind`)
pub fn vendor(label: &str) -> &'static str {
    let l = label.to_lowercase();
    for (prefix, v) in [("org.gnome.", "GNOME"), ("org.kde.", "KDE"), ("org.freedesktop.", "freedesktop.org"), ("com.google.", "Google"), ("org.mozilla.", "Mozilla"), ("com.valvesoftware.", "Valve")] {
        if l.starts_with(prefix) {
            return v;
        }
    }
    "Other (third party)"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_(name: &str, exe: &str, user: &str) -> ProcInfo {
        ProcInfo { pid: 4242, name: name.into(), exe: exe.into(), user: user.into(), app: name.into(), ..Default::default() }
    }

    #[test]
    fn known_linux_programs_are_described_and_the_important_ones_are_protected() {
        let sd = describe(&proc_("systemd", "/usr/lib/systemd/systemd", "root"));
        assert_eq!((sd.kind, sd.safety), (Kind::System, Safety::Never));
        assert_eq!(describe(&proc_("niri", "/usr/bin/niri", "h")).safety, Safety::Never, "ending the compositor ends the session");
        assert_eq!(describe(&proc_("dbus-broker", "/usr/bin/dbus-broker", "h")).safety, Safety::Never);
        assert_eq!(describe(&proc_("pipewire", "/usr/bin/pipewire", "h")).safety, Safety::Restarts);
        assert_eq!(describe(&proc_("firefox", "/usr/lib64/firefox/firefox", "h")).kind, Kind::App);
    }

    #[test]
    fn unknown_programs_are_described_by_where_they_live() {
        assert_eq!(describe(&proc_("kworker/3:1-events", "", "root")).safety, Safety::Never, "a kernel thread is not a program to close");
        let fp = describe(&proc_("com.spotify.Client", "/app/extra/spotify", "h"));
        assert!(fp.beginner.contains("Flatpak"));
        assert!(describe(&proc_("Obsidian", "/tmp/.mount_ObsidiXyz/obsidian", "h")).intermediate.contains("AppImage"));
        assert!(describe(&proc_("mytool", "/opt/vendor/mytool", "h")).advanced.contains("rpm -qf"));
        assert_eq!(describe(&proc_("auditd", "/usr/sbin/auditd", "root")).safety, Safety::Never);
        let unknown = describe(&proc_("zzz", "", "h"));
        assert_eq!(unknown.kind, Kind::Unknown);
        assert!(unknown.advanced.contains("/proc/4242/exe"));
    }

    #[test]
    fn firefox_helpers_are_helpers_of_the_browser_and_safe_to_close() {
        let mut p = proc_("Isolated Web Co", "/usr/lib64/firefox/firefox", "h");
        p.app = "firefox".into();
        let i = describe(&p);
        assert_eq!((i.kind, i.safety), (Kind::Helper, Safety::Yes));
        assert!(i.beginner.contains("firefox"));
    }

    #[test]
    fn no_macos_wording_is_left_in_what_people_read() {
        for k in K {
            for t in [k.b, k.i, k.a, k.title] {
                for bad in ["launchd", "Apple", "macOS", "Cmd+", "plist", "Spotlight", "Finder"] {
                    assert!(!t.contains(bad), "{} mentions {bad}", k.name);
                }
            }
        }
    }
}
