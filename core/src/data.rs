//! Data model plus the background collectors that read the real system.
//!
//! Fast loop (1 s): CPU, memory, processes, disks, network rates - via `sysinfo`.
//! Slow loop (6 s+): things that need macOS tools (vm_stat, pmset, lsof, diskutil, launchd).

use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sysinfo::{
    Disks, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind,
    Users,
};

#[derive(Clone, Default, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub name: String,
    pub exe: String,
    pub cmd: String,
    pub user: String,
    pub cpu: f32,
    pub mem: u64,
    pub virt: u64,
    pub status: String,
    pub run_secs: u64,
    pub start_time: u64,
    pub read_bps: u64,
    pub write_bps: u64,
    /// what the application is called (from its launcher entry when it has one) and its stable key: the same on every page
    pub app: String,
    pub app_id: String,
    /// its parent belongs to the same launcher-backed application: it is that application's helper, not the application
    pub app_child: bool,
    pub cpu_time_s: u64,
    pub total_read: u64,
    pub total_written: u64,
    pub threads: u32,
    pub nice: i32,
    pub pri: i32,
}

#[derive(Clone, Default, Debug)]
pub struct PsInfo {
    pub cpu_time_s: u64,
    pub nice: i32,
    pub pri: i32,
    pub threads: u32,
}

#[derive(Clone, Default, Debug)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub total: u64,
    pub avail: u64,
    pub removable: bool,
    pub kind: String,
}

#[derive(Clone, Default, Debug)]
pub struct NetIf {
    pub name: String,
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub rx_err: u64,
    pub tx_err: u64,
    pub mac: String,
    pub ips: Vec<String>,
}

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub cpu_total: f32,
    pub cores: Vec<f32>,
    pub cpu_brand: String,
    pub cpu_freq_mhz: u64,
    pub physical_cores: usize,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_avail: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    /// bytes per second swapped in and out right now (None: this system does not say)
    pub swap_in_bps: Option<u64>,
    pub swap_out_bps: Option<u64>,
    /// share of the last 10 s some program (some) or all programs (full) waited for memory, in percent (None: no pressure information on this kernel)
    pub psi_mem: Option<(f32, f32)>,
    pub procs: Vec<ProcInfo>,
    pub disks: Vec<DiskInfo>,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub disk_read_since_start: u64,
    pub disk_write_since_start: u64,
    pub nets: Vec<NetIf>,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub uptime: u64,
    pub load: (f64, f64, f64),
    pub host: String,
    pub os: String,
    pub kernel: String,
    pub boot_time: u64,
}

#[derive(Clone, Default, Debug)]
pub struct VmStat {
    pub page_size: u64,
    pub free: u64,
    pub active: u64,
    pub inactive: u64,
    pub wired: u64,
    pub compressed: u64,
    pub speculative: u64,
    pub file_backed: u64,
    pub anonymous: u64,
    pub swapins: u64,
    pub swapouts: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Battery {
    pub percent: Option<u32>,
    pub state: String,
    pub remaining: String,
    pub on_ac: bool,
    pub cycles: Option<u32>,
    pub condition: String,
    pub max_capacity: String,
}

#[derive(Clone, Default, Debug)]
pub struct DriveHealth {
    pub device: String,
    pub media_name: String,
    pub smart: String,
    pub solid_state: Option<bool>,
    pub internal: Option<bool>,
    pub protocol: String,
    pub size: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Conn {
    pub pid: u32,
    pub process: String,
    pub proto: String,
    pub local: String,
    pub remote: String,
    pub state: String,
}

#[derive(Clone, Default, Debug)]
pub struct StartupItem {
    pub label: String,
    pub program: String,
    pub path: String,
    pub scope: String,
    pub run_at_load: bool,
    pub keep_alive: bool,
    pub disabled: bool,
    pub running_pid: Option<u32>,
    pub last_exit: Option<i32>,
    /// added by the person or an administrator (their own autostart entry, a unit under ~/.config or /etc), not shipped with the system
    pub user_added: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Hardware {
    pub model_name: String,
    pub model_id: String,
    pub chip: String,
    pub memory: String,
    pub perf_cores: Option<u32>,
    pub eff_cores: Option<u32>,
}

#[derive(Clone, Default, Debug)]
pub struct NetApp {
    pub name: String,
    pub pid: u32,
    pub rx_bps: u64,
    pub tx_bps: u64,
}

#[derive(Clone, Default, Debug)]
pub struct EnergyApp {
    pub name: String,
    pub pid: u32,
    pub power: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CrashKind {
    AppCrash,
    Jetsam,
    KernelPanic,
    CpuResource,
    DiskWrites,
    Hang,
    UserFault,
    Other,
}

impl CrashKind {
    pub fn label(self) -> &'static str {
        match self {
            CrashKind::AppCrash => "App crash",
            CrashKind::Jetsam => "Out of memory",
            CrashKind::KernelPanic => "System crash",
            CrashKind::CpuResource => "Heavy CPU",
            CrashKind::DiskWrites => "Heavy disk writes",
            CrashKind::Hang => "Not responding",
            CrashKind::UserFault => "App fault",
            CrashKind::Other => "Diagnostic",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CrashReport {
    pub when: String,
    pub epoch: u64,
    pub kind: CrashKind,
    pub process: String,
    pub headline: String,
    pub plain: String,
    pub details: Vec<(String, String)>,
    pub path: String,
}

#[derive(Clone, Default, Debug)]
pub struct ShutdownInfo {
    pub code: Option<i32>,
    pub plain: String,
    pub checked: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Slow {
    pub net_apps: Vec<NetApp>,
    pub energy: Vec<EnergyApp>,
    pub crashes: Vec<CrashReport>,
    pub shutdown: ShutdownInfo,
    pub vm: Option<VmStat>,
    pub battery: Option<Battery>,
    pub speed_limit: Option<u32>,
    pub drives: Vec<DriveHealth>,
    pub conns: Vec<Conn>,
    pub startup: Vec<StartupItem>,
    /// services in the failed state (the user's manager and the system's)
    pub failed: Vec<crate::linux::FailedUnit>,
    pub hardware: Hardware,
    pub ps: std::collections::HashMap<u32, PsInfo>,
    pub ready: bool,
}

#[derive(Default)]
pub struct Shared {
    pub usage: crate::history::UsageStore,
    pub snap: Option<Snapshot>,
    pub slow: Slow,
    pub seq: u64,
    pub slow_seq: u64,
}

pub type SharedRef = Arc<Mutex<Shared>>;

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() && out.stdout.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn app_group(exe: &str, name: &str) -> String {
    if let Some(i) = exe.find(".app/") {
        let head = &exe[..i];
        // Use the outermost app bundle so helpers group with their parent app.
        let first = exe.find(".app/").unwrap_or(i);
        let base = &exe[..first];
        let n = base.rsplit('/').next().unwrap_or(head);
        return n.to_string();
    }
    name.to_string()
}

/// asked to be called whenever new readings are ready (the app asks its window to repaint)
pub type Repaint = Option<std::sync::Arc<dyn Fn() + Send + Sync>>;

fn kick(r: &Repaint) {
    if let Some(c) = r {
        c();
    }
}

/// Starts every collector thread. `ctx` is None for the headless background recorder.
pub fn spawn(shared: SharedRef, ctx: Repaint) {
    if let Ok(mut g) = shared.lock() {
        g.usage = crate::history::UsageStore::load();
    }
    let (s1, c1) = (shared.clone(), ctx.clone());
    std::thread::spawn(move || fast_loop(s1, c1));
    let (s2, c2) = (shared.clone(), ctx.clone());
    std::thread::spawn(move || slow_loop(s2, c2));
    let (s3, c3) = (shared.clone(), ctx.clone());
    std::thread::spawn(move || usage_loop(s3, c3));
    std::thread::spawn(move || crash_loop(shared, ctx));
}

fn demo_mode() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NEMO_MONITOR_DEMO").is_ok())
}

/// a stand-in name for a program that is not part of the system (see `demo_mode`); the system's own programs and kernel threads keep theirs
pub fn demo_rename(name: String, exe: String, cmd: String) -> (String, String, String) {
    const POOL: &[&str] = &["firefox", "code", "kitty", "thunderbird", "libreoffice", "gimp", "obs", "inkscape", "blender", "krita", "vlc", "audacity", "evince", "telegram", "spotify", "okular"];
    if exe.is_empty() || exe.starts_with("/usr/lib/systemd") || exe.starts_with("/usr/sbin") || exe.starts_with("/usr/libexec") {
        return (name, exe, cmd);
    }
    let probe = ProcInfo { name: name.clone(), exe: exe.clone(), ..Default::default() };
    let info = crate::knowledge::describe(&probe);
    if crate::knowledge::is_known(&name) && matches!(info.kind, crate::knowledge::Kind::System | crate::knowledge::Kind::Background) {
        return (name, exe, cmd);
    }
    let mut h = 1469598103934665603u64;
    for b in name.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    let n = POOL[(h % POOL.len() as u64) as usize].to_string();
    let e = format!("/usr/bin/{n}");
    (n, e.clone(), e)
}

/// Refresh the named programs, then forget the ones that are gone: with a list of numbers sysinfo only drops a program when it is asked about it, so the ones that
/// ended since the last round are named in a second, small call.
#[cfg(target_os = "linux")]
fn refresh_programs(sys: &mut System, alive: &[sysinfo::Pid], pk: ProcessRefreshKind) {
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(alive), true, pk);
    let live: std::collections::HashSet<sysinfo::Pid> = alive.iter().copied().collect();
    let gone: Vec<sysinfo::Pid> = sys.processes().keys().filter(|p| !live.contains(p)).copied().collect();
    if !gone.is_empty() {
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&gone), true, pk);
    }
}

fn fast_loop(shared: SharedRef, ctx: Repaint) {
    let mut sys = System::new();
    let mut users = Users::new_with_refreshed_list();
    let mut disks = Disks::new_with_refreshed_list();
    let mut nets = Networks::new_with_refreshed_list();
    sys.refresh_cpu_all();
    let mut last = Instant::now();
    let mut tick = 0u64;
    let mut read_total = 0u64;
    let mut write_total = 0u64;
    let mut net_prev: HashMap<String, (u64, u64)> = HashMap::new();
    let mut swap_prev: Option<(u64, u64, Instant)> = None;
    let pk = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_user(UpdateKind::OnlyIfNotSet)
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet);
    loop {
        std::thread::sleep(Duration::from_millis(1000));
        let now = Instant::now();
        let dt = (now - last).as_secs_f64().max(0.2);
        last = now;
        tick += 1;

        sys.refresh_cpu_usage();
        sys.refresh_memory_specifics(MemoryRefreshKind::everything());
        // only the programs, not their threads: asking for "all" makes sysinfo read the stat files of every thread of every program every second (some two thousand
        // reads here, for rows that are then thrown away); naming the program numbers skips them
        #[cfg(target_os = "linux")]
        {
            let pids: Vec<sysinfo::Pid> = std::fs::read_dir("/proc").into_iter().flatten().filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().and_then(|n| n.parse::<usize>().ok())).map(sysinfo::Pid::from).collect();
            refresh_programs(&mut sys, &pids, pk);
        }
        #[cfg(not(target_os = "linux"))]
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, pk);
        if tick % 15 == 0 {
            users.refresh();
            disks = Disks::new_with_refreshed_list();
        } else {
            disks.refresh(true);
        }
        nets.refresh(true);

        let mut procs = Vec::with_capacity(sys.processes().len());
        let mut dr = 0u64;
        let mut dw = 0u64;
        for (pid, p) in sys.processes() {
            // sysinfo also lists every thread of every process as a process on Linux: the list is of programs, not of their threads (ps -e agrees)
            if p.thread_kind().is_some() {
                continue;
            }
            let name = p.name().to_string_lossy().into_owned();
            let exe = p.exe().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
            let cmd = p
                .cmd()
                .iter()
                .map(|c| c.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            let du = p.disk_usage();
            let (rb, wb) = if tick <= 2 { (0, 0) } else { (du.read_bytes, du.written_bytes) };
            dr += rb;
            dw += wb;
            let user = p
                .user_id()
                .and_then(|u| users.get_user_by_id(u))
                .map(|u| u.name().to_string())
                .unwrap_or_default();
            // NEMO_MONITOR_DEMO=1 (for the pictures in the README): the names of programs that are not the system's own are replaced by common application names, so a
            // screenshot does not show what is running on the machine it was taken on
            let (name, exe, cmd) = if demo_mode() { demo_rename(name, exe, cmd) } else { (name, exe, cmd) };
            let app = app_group(&exe, &name);
            procs.push(ProcInfo {
                pid: pid.as_u32(),
                ppid: p.parent().map(|x| x.as_u32()),
                name,
                exe,
                cmd,
                user,
                cpu: p.cpu_usage(),
                mem: p.memory(),
                virt: p.virtual_memory(),
                status: format!("{:?}", p.status()),
                run_secs: p.run_time(),
                start_time: p.start_time(),
                read_bps: (rb as f64 / dt) as u64,
                write_bps: (wb as f64 / dt) as u64,
                app,
                app_id: String::new(),
                app_child: false,
                cpu_time_s: 0,
                total_read: du.total_read_bytes,
                total_written: du.total_written_bytes,
                threads: 0,
                nice: 0,
                pri: 0,
            });
        }
        // one identity for every process, resolved with its parent's, so an application and its helpers carry the same name everywhere
        {
            let ix = crate::identity::shared_index();
            let ids = crate::identity::resolve_all(&procs, &|p| crate::identity::cgroup_app_id(&crate::classify::cgroup_cached(p)), &ix);
            for (p, id) in procs.iter_mut().zip(ids) {
                p.app = id.name;
                p.app_id = id.id;
            }
            let ids_by_pid: HashMap<u32, String> = procs.iter().map(|p| (p.pid, p.app_id.clone())).collect();
            for p in procs.iter_mut() {
                p.app_child = !p.app_id.starts_with("program:") && p.ppid.and_then(|pp| ids_by_pid.get(&pp)).is_some_and(|pid| *pid == p.app_id);
            }
        }
        read_total += dr;
        write_total += dw;

        let mut net_list = Vec::new();
        let (mut rx, mut tx) = (0u64, 0u64);
        for (name, d) in nets.iter() {
            let cur = (d.total_received(), d.total_transmitted());
            let prev = net_prev.insert(name.clone(), cur).unwrap_or(cur);
            let rbps = (cur.0.saturating_sub(prev.0) as f64 / dt) as u64;
            let tbps = (cur.1.saturating_sub(prev.1) as f64 / dt) as u64;
            if !name.starts_with("lo") {
                rx += rbps;
                tx += tbps;
            }
            net_list.push(NetIf {
                name: name.clone(),
                rx_bps: rbps,
                tx_bps: tbps,
                rx_total: cur.0,
                tx_total: cur.1,
                rx_err: d.total_errors_on_received(),
                tx_err: d.total_errors_on_transmitted(),
                mac: d.mac_address().to_string(),
                ips: d.ip_networks().iter().map(|i| i.addr.to_string()).collect(),
            });
        }

        let mut disk_list: Vec<DiskInfo> = Vec::new();
        for d in disks.list() {
            let mount = d.mount_point().to_string_lossy().into_owned();
            if mount.starts_with("/System/Volumes/") && mount != "/System/Volumes/Data" {
                continue;
            }
            if mount.starts_with("/private/var/vm") {
                continue;
            }
            disk_list.push(DiskInfo {
                name: d.name().to_string_lossy().into_owned(),
                mount,
                fs: d.file_system().to_string_lossy().into_owned(),
                total: d.total_space(),
                avail: d.available_space(),
                removable: d.is_removable(),
                kind: format!("{:?}", d.kind()),
            });
        }

        // APFS volumes of one container share the same space: keep the first of each.
        disk_list.sort_by_key(|d| d.mount.len());
        let mut seen: Vec<(String, u64)> = Vec::new();
        disk_list.retain(|d| {
            let k = (d.name.clone(), d.total);
            if seen.contains(&k) { false } else { seen.push(k); true }
        });

        // swap activity and memory pressure (Linux): what actually says the machine is short of memory, unlike how much swap is occupied
        let swap_rates = {
            let now = Instant::now();
            let cur = std::fs::read_to_string("/proc/vmstat").ok().and_then(|t| crate::collect::memory::parse_vmstat_swap(&t));
            let r = match (cur, swap_prev) {
                (Some((i, o)), Some((pi, po, t0))) => {
                    let secs = now.duration_since(t0).as_secs_f64().max(0.2);
                    (Some((i.saturating_sub(pi) as f64 * 4096.0 / secs) as u64), Some((o.saturating_sub(po) as f64 * 4096.0 / secs) as u64))
                }
                _ => (None, None),
            };
            swap_prev = cur.map(|(i, o)| (i, o, now));
            r
        };
        let psi_mem = std::fs::read_to_string("/proc/pressure/memory").ok().and_then(|t| {
            let v = crate::collect::memory::parse_psi(&t);
            let some = v.iter().find(|r| r.0 == "some")?.1 as f32;
            let full = v.iter().find(|r| r.0 == "full").map(|r| r.1 as f32).unwrap_or(0.0);
            Some((some, full))
        });
        let cpus = sys.cpus();
        let la = System::load_average();
        let snap = Snapshot {
            cpu_total: sys.global_cpu_usage(),
            cores: cpus.iter().map(|c| c.cpu_usage()).collect(),
            cpu_brand: cpus.first().map(|c| c.brand().to_string()).unwrap_or_default(),
            cpu_freq_mhz: cpus.iter().map(|c| c.frequency()).max().unwrap_or(0),
            physical_cores: sys.physical_core_count().unwrap_or(cpus.len()),
            mem_total: sys.total_memory(),
            mem_used: sys.used_memory(),
            mem_avail: sys.available_memory(),
            swap_total: sys.total_swap(),
            swap_used: sys.used_swap(),
            swap_in_bps: swap_rates.0,
            swap_out_bps: swap_rates.1,
            psi_mem,
            procs,
            disks: disk_list,
            disk_read_bps: (dr as f64 / dt) as u64,
            disk_write_bps: (dw as f64 / dt) as u64,
            disk_read_since_start: read_total,
            disk_write_since_start: write_total,
            nets: net_list,
            net_rx_bps: rx,
            net_tx_bps: tx,
            uptime: System::uptime(),
            load: (la.one, la.five, la.fifteen),
            host: System::host_name().unwrap_or_default(),
            os: System::long_os_version().unwrap_or_default(),
            kernel: System::kernel_version().unwrap_or_default(),
            boot_time: System::boot_time(),
        };
        if let Ok(mut g) = shared.lock() {
            g.snap = Some(snap);
            g.seq += 1;
        }
        kick(&ctx);
    }
}

fn slow_loop(shared: SharedRef, ctx: Repaint) {
    let mut n = 0u64;
    loop {
        // Cheap things every round.
        let vm = read_vm_stat();
        let speed_limit = read_speed_limit();
        let conns = read_connections();
        let ps = read_ps();
        let (bat_now, on_ac) = read_battery_now();
        let (old_hw, old_drives, old_bat_health, old_startup) = {
            let g = shared.lock().unwrap();
            (g.slow.hardware.clone(), g.slow.drives.clone(), g.slow.battery.clone(), (g.slow.startup.clone(), g.slow.failed.clone()))
        };
        // Expensive things on the first round and then rarely.
        let hardware = if n % 50 == 0 { read_hardware() } else { old_hw };
        let drives = if n % 10 == 0 { read_drives() } else { old_drives };
        let (startup, failed) = if n % 5 == 0 { (read_startup(), if std::env::var("NEMO_MONITOR_FAKE_FAILED").is_ok_and(|v| v == "1") { crate::linux::fake_failed() } else if cfg!(target_os = "linux") { crate::linux::failed_units() } else { vec![] }) } else { old_startup };
        let mut bat = bat_now;
        if let Some(b) = bat.as_mut() {
            b.on_ac = on_ac;
            if n % 10 == 0 || old_bat_health.is_none() {
                read_battery_health(b);
            } else if let Some(o) = &old_bat_health {
                b.cycles = o.cycles;
                b.condition = o.condition.clone();
                b.max_capacity = o.max_capacity.clone();
            }
        }
        if let Ok(mut g) = shared.lock() {
            // Assign field by field: other collector threads own the remaining fields.
            g.slow.vm = vm;
            g.slow.speed_limit = speed_limit;
            g.slow.conns = conns;
            g.slow.ps = ps;
            g.slow.hardware = hardware;
            g.slow.drives = drives;
            g.slow.startup = startup;
            g.slow.failed = failed;
            g.slow.battery = bat;
            g.slow.ready = true;
            g.slow_seq += 1;
        }
        kick(&ctx);
        n += 1;
        std::thread::sleep(Duration::from_secs(6));
    }
}

/// Per-app network rates (nettop) and energy impact (top), accumulated into daily totals.
fn usage_loop(shared: SharedRef, ctx: Repaint) {
    let mut last = std::time::Instant::now();
    let mut saved = std::time::Instant::now();
    loop {
        let net = read_nettop();
        let energy = read_energy();
        let dt = last.elapsed().as_secs_f64().clamp(1.0, 60.0);
        last = std::time::Instant::now();
        if let Ok(mut g) = shared.lock() {
            for a in &net {
                g.usage.add_net(&a.name, a.rx_bps, a.tx_bps);
            }
            for e in &energy {
                g.usage.add_energy(&e.name, e.power as f64 * dt);
            }
            if g.usage.dirty && saved.elapsed().as_secs() >= 60 {
                g.usage.save();
                saved = std::time::Instant::now();
            }
            g.slow.net_apps = net;
            g.slow.energy = energy;
            g.slow_seq += 1;
        }
        kick(&ctx);
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Crash / panic reports and the previous shutdown cause.
fn crash_loop(shared: SharedRef, ctx: Repaint) {
    let mut first = true;
    loop {
        let reports = crate::crashes::scan_reports();
        let (uptime, boot) = (System::uptime(), System::boot_time());
        let shutdown = if first { Some(crate::crashes::read_shutdown(uptime, boot)) } else { None };
        if let Ok(mut g) = shared.lock() {
            g.slow.crashes = reports;
            if let Some(sd) = shutdown {
                g.slow.shutdown = sd;
            }
            g.slow_seq += 1;
        }
        first = false;
        kick(&ctx);
        std::thread::sleep(Duration::from_secs(90));
    }
}

fn read_nettop() -> Vec<NetApp> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let Some(txt) = run("nettop", &["-P", "-L", "2", "-s", "1", "-x", "-J", "bytes_in,bytes_out"]) else { return vec![] };
    let mut blocks: Vec<std::collections::HashMap<String, (u32, u64, u64)>> = Vec::new();
    for l in txt.lines() {
        if l.starts_with(",bytes_in") {
            blocks.push(std::collections::HashMap::new());
            continue;
        }
        let Some(cur) = blocks.last_mut() else { continue };
        let f: Vec<&str> = l.split(',').collect();
        if f.len() < 3 {
            continue;
        }
        let (name, pid) = match f[0].rsplit_once('.') {
            Some((n, p)) => (n.to_string(), p.parse::<u32>().unwrap_or(0)),
            None => (f[0].to_string(), 0),
        };
        let rx = f[1].parse::<u64>().unwrap_or(0);
        let tx = f[2].parse::<u64>().unwrap_or(0);
        cur.insert(format!("{}.{}", name, pid), (pid, rx, tx));
        let _ = name;
    }
    if blocks.len() < 2 {
        return vec![];
    }
    let (a, b) = (&blocks[blocks.len() - 2], &blocks[blocks.len() - 1]);
    let mut by_app: std::collections::HashMap<String, NetApp> = std::collections::HashMap::new();
    for (k, (pid, rx, tx)) in b {
        let (prx, ptx) = a.get(k).map(|x| (x.1, x.2)).unwrap_or((*rx, *tx));
        let drx = rx.saturating_sub(prx);
        let dtx = tx.saturating_sub(ptx);
        if drx + dtx == 0 {
            continue;
        }
        let name = k.rsplit_once('.').map(|x| x.0).unwrap_or(k).to_string();
        let e = by_app.entry(name.clone()).or_insert(NetApp { name, pid: *pid, rx_bps: 0, tx_bps: 0 });
        e.rx_bps += drx;
        e.tx_bps += dtx;
    }
    let mut v: Vec<NetApp> = by_app.into_values().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.rx_bps + x.tx_bps));
    v.truncate(40);
    v
}

fn read_energy() -> Vec<EnergyApp> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let Some(txt) = run("top", &["-l", "2", "-s", "1", "-n", "25", "-o", "power", "-stats", "pid,command,power"]) else { return vec![] };
    // take the last block (the second sample has meaningful values)
    let last = txt.rsplit("PID").next().unwrap_or("");
    let mut v = Vec::new();
    for l in last.lines().skip(1) {
        let toks: Vec<&str> = l.split_whitespace().collect();
        if toks.len() < 3 {
            continue;
        }
        let (Ok(pid), Ok(pw)) = (toks[0].parse::<u32>(), toks[toks.len() - 1].parse::<f32>()) else { continue };
        let name = toks[1..toks.len() - 1].join(" ");
        if pw > 0.0 {
            v.push(EnergyApp { name, pid, power: pw });
        }
    }
    v
}

// ---------- macOS readers (all return None / empty elsewhere) ----------

fn read_vm_stat() -> Option<VmStat> {
    if cfg!(target_os = "linux") {
        return crate::linux::vm_stat();
    }
    let out = run("vm_stat", &[])?;
    let mut v = VmStat::default();
    for (i, line) in out.lines().enumerate() {
        if i == 0 {
            if let Some(p) = line.split("page size of ").nth(1) {
                v.page_size = p.split_whitespace().next()?.parse().ok()?;
            }
            continue;
        }
        let Some((k, val)) = line.split_once(':') else { continue };
        let n: u64 = val.trim().trim_end_matches('.').parse().unwrap_or(0);
        match k.trim() {
            "Pages free" => v.free = n,
            "Pages active" => v.active = n,
            "Pages inactive" => v.inactive = n,
            "Pages speculative" => v.speculative = n,
            "Pages wired down" => v.wired = n,
            "Pages occupied by compressor" => v.compressed = n,
            "File-backed pages" => v.file_backed = n,
            "Anonymous pages" => v.anonymous = n,
            "Swapins" => v.swapins = n,
            "Swapouts" => v.swapouts = n,
            _ => {}
        }
    }
    if v.page_size == 0 {
        v.page_size = 16384;
    }
    Some(v)
}

fn read_speed_limit() -> Option<u32> {
    if cfg!(target_os = "linux") {
        return crate::linux::speed_limit();
    }
    let out = run("pmset", &["-g", "therm"])?;
    for l in out.lines() {
        if let Some(r) = l.trim().strip_prefix("CPU_Speed_Limit") {
            return r.split('=').nth(1)?.trim().parse().ok();
        }
    }
    None
}

fn read_battery_now() -> (Option<Battery>, bool) {
    if cfg!(target_os = "linux") {
        let base = std::path::Path::new("/sys/class/power_supply/BAT0");
        let pct = std::fs::read_to_string(base.join("capacity")).ok().and_then(|t| t.trim().parse::<u32>().ok());
        let state = std::fs::read_to_string(base.join("status")).unwrap_or_default().trim().to_string();
        return match pct {
            Some(p) => (Some(Battery { percent: Some(p), on_ac: state != "Discharging", state: state.to_lowercase(), ..Default::default() }), state != "Discharging"),
            None => (None, true),
        };
    }
    if !cfg!(target_os = "macos") {
        return (None, true);
    }
    let Some(out) = run("pmset", &["-g", "batt"]) else { return (None, false) };
    let on_ac = out.contains("AC Power");
    for l in out.lines() {
        if l.contains("InternalBattery") {
            let rest = l.split('\t').nth(1).unwrap_or("");
            let mut parts = rest.split(';').map(|s| s.trim());
            let pct = parts.next().and_then(|p| p.trim_end_matches('%').parse().ok());
            let state = parts.next().unwrap_or("").to_string();
            let rem = parts.next().unwrap_or("").split(" present").next().unwrap_or("").to_string();
            return (
                Some(Battery { percent: pct, state, remaining: rem, ..Default::default() }),
                on_ac,
            );
        }
    }
    (None, on_ac)
}

fn read_battery_health(b: &mut Battery) {
    if cfg!(target_os = "linux") {
        return crate::linux::battery_health(b);
    }
    let Some(out) = run("system_profiler", &["SPPowerDataType", "-json"]) else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) else { return };
    let Some(items) = v.get("SPPowerDataType").and_then(|x| x.as_array()) else { return };
    for it in items {
        if let Some(h) = it.get("sppower_battery_health_info") {
            b.cycles = h.get("sppower_battery_cycle_count").and_then(|x| x.as_u64()).map(|x| x as u32);
            b.condition = h
                .get("sppower_battery_health")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            b.max_capacity = h
                .get("sppower_battery_health_maximum_capacity")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
        }
    }
}

fn read_hardware() -> Hardware {
    let mut h = Hardware::default();
    if cfg!(target_os = "linux") {
        crate::linux::hardware(&mut h);
        return h;
    }
    if !cfg!(target_os = "macos") {
        return h;
    }
    if let Some(out) = run("system_profiler", &["SPHardwareDataType", "-json"]) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) {
            if let Some(it) = v.get("SPHardwareDataType").and_then(|x| x.get(0)) {
                let s = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                h.model_name = s("machine_name");
                h.model_id = s("machine_model");
                h.chip = if !s("chip_type").is_empty() { s("chip_type") } else { s("cpu_type") };
                h.memory = s("physical_memory");
                h.perf_cores = run("sysctl", &["-n", "hw.perflevel0.logicalcpu"]).and_then(|x| x.trim().parse().ok());
                h.eff_cores = run("sysctl", &["-n", "hw.perflevel1.logicalcpu"]).and_then(|x| x.trim().parse().ok());
            }
        }
    }
    h
}

fn read_ps() -> std::collections::HashMap<u32, PsInfo> {
    let mut m: std::collections::HashMap<u32, PsInfo> = std::collections::HashMap::new();
    if let Some(txt) = run("ps", &["-axo", "pid=,nice=,pri=,time="]) {
        for l in txt.lines() {
            let mut it = l.split_whitespace();
            if let (Some(p), Some(n), Some(r), Some(t)) = (it.next(), it.next(), it.next(), it.next()) {
                if let (Ok(p), Ok(n), Ok(r)) = (p.parse::<u32>(), n.parse::<i32>(), r.parse::<i32>()) {
                    // "96:57.67" (min:sec.frac) or "1:02:03.45" (h:min:sec.frac)
                    let secs = t.split(':').fold(0.0f64, |acc, part| acc * 60.0 + part.parse::<f64>().unwrap_or(0.0));
                    m.insert(p, PsInfo { cpu_time_s: secs as u64, nice: n, pri: r, threads: 0 });
                }
            }
        }
    }
    // One output row per thread: count rows per pid.
    if let Some(txt) = run("ps", &["-axM", "-o", "pid="]) {
        for l in txt.lines() {
            if let Some(Ok(p)) = l.split_whitespace().last().map(|t| t.parse::<u32>()) {
                if let Some(e) = m.get_mut(&p) {
                    e.threads += 1;
                }
            }
        }
    }
    m
}

fn read_drives() -> Vec<DriveHealth> {
    if cfg!(target_os = "linux") {
        return crate::linux::drives();
    }
    let mut out = Vec::new();
    let Some(txt) = run("diskutil", &["info", "-plist", "/"]) else { return out };
    let Ok(v) = plist::Value::from_reader_xml(txt.as_bytes()) else { return out };
    let Some(d) = v.as_dictionary() else { return out };
    let s = |k: &str| d.get(k).and_then(|x| x.as_string()).unwrap_or("").to_string();
    let b = |k: &str| d.get(k).and_then(|x| x.as_boolean());
    out.push(DriveHealth {
        device: s("ParentWholeDisk"),
        media_name: s("MediaName"),
        smart: s("SMARTStatus"),
        solid_state: b("SolidState"),
        internal: b("Internal"),
        protocol: s("BusProtocol"),
        size: d.get("TotalSize").and_then(|x| x.as_unsigned_integer()).unwrap_or(0),
    });
    out
}

fn read_connections() -> Vec<Conn> {
    if cfg!(target_os = "linux") {
        return crate::linux::connections();
    }
    let Some(txt) = run("lsof", &["-nP", "-i", "-F", "pcPnT"]) else { return vec![] };
    let mut out = Vec::new();
    let (mut pid, mut cmd) = (0u32, String::new());
    let mut cur: Option<Conn> = None;
    let flush = |cur: &mut Option<Conn>, out: &mut Vec<Conn>| {
        if let Some(c) = cur.take() {
            if !c.local.is_empty() {
                out.push(c);
            }
        }
    };
    for line in txt.lines() {
        let (tag, rest) = line.split_at(1.min(line.len()));
        match tag {
            "p" => {
                flush(&mut cur, &mut out);
                pid = rest.parse().unwrap_or(0);
            }
            "c" => cmd = rest.replace("\\x20", " "),
            "f" => {
                flush(&mut cur, &mut out);
                cur = Some(Conn { pid, process: cmd.clone(), ..Default::default() });
            }
            "P" => {
                if let Some(c) = cur.as_mut() {
                    c.proto = rest.to_string();
                }
            }
            "n" => {
                if let Some(c) = cur.as_mut() {
                    match rest.split_once("->") {
                        Some((l, r)) => {
                            c.local = l.to_string();
                            c.remote = r.to_string();
                        }
                        None => c.local = rest.to_string(),
                    }
                }
            }
            "T" => {
                if let Some(st) = rest.strip_prefix("ST=") {
                    if let Some(c) = cur.as_mut() {
                        c.state = st.to_string();
                    }
                }
            }
            _ => {}
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn read_startup() -> Vec<StartupItem> {
    if cfg!(target_os = "macos") {
        read_startup_macos()
    } else if cfg!(target_os = "linux") {
        crate::linux::startup()
    } else if cfg!(target_os = "windows") {
        read_startup_windows()
    } else {
        vec![]
    }
}

fn read_startup_windows() -> Vec<StartupItem> {
    let mut items = Vec::new();
    for (hive, scope) in [("HKCU", "Your login (Run key)"), ("HKLM", "Every user login (Run key)")] {
        let key = format!("{}\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", hive);
        let Some(txt) = run("reg", &["query", &key]) else { continue };
        for l in txt.lines() {
            let parts: Vec<&str> = l.trim().splitn(3, "    ").collect();
            if parts.len() == 3 && parts[1].starts_with("REG_") {
                items.push(StartupItem { label: parts[0].to_string(), program: parts[2].to_string(), path: key.clone(), scope: scope.into(), run_at_load: true, ..Default::default() });
            }
        }
    }
    items
}

fn read_startup_macos() -> Vec<StartupItem> {
    let mut running: HashMap<String, (Option<u32>, Option<i32>)> = HashMap::new();
    if let Some(txt) = run("launchctl", &["list"]) {
        for l in txt.lines().skip(1) {
            let mut it = l.split_whitespace();
            let (pid, st, label) = (it.next(), it.next(), it.next());
            if let (Some(pid), Some(st), Some(label)) = (pid, st, label) {
                running.insert(label.to_string(), (pid.parse().ok(), st.parse().ok()));
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        (format!("{home}/Library/LaunchAgents"), "Your login (user agent)"),
        ("/Library/LaunchAgents".to_string(), "Every user login (system-wide agent)"),
        ("/Library/LaunchDaemons".to_string(), "Computer start (system daemon)"),
    ];
    let mut items = Vec::new();
    for (dir, scope) in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("plist") {
                continue;
            }
            let Ok(v) = plist::Value::from_file(&path) else { continue };
            let Some(d) = v.as_dictionary() else { continue };
            let label = d
                .get("Label")
                .and_then(|x| x.as_string())
                .map(|s| s.to_string())
                .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            let program = d
                .get("Program")
                .and_then(|x| x.as_string())
                .map(|s| s.to_string())
                .or_else(|| {
                    d.get("ProgramArguments")
                        .and_then(|x| x.as_array())
                        .and_then(|a| a.first())
                        .and_then(|x| x.as_string())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            let keep_alive = match d.get("KeepAlive") {
                Some(plist::Value::Boolean(b)) => *b,
                Some(plist::Value::Dictionary(_)) => true,
                _ => false,
            };
            let (pid, ex) = running.get(&label).cloned().unwrap_or((None, None));
            items.push(StartupItem {
                label,
                program,
                path: path.to_string_lossy().into_owned(),
                scope: scope.to_string(),
                run_at_load: d.get("RunAtLoad").and_then(|x| x.as_boolean()).unwrap_or(false),
                keep_alive,
                disabled: d.get("Disabled").and_then(|x| x.as_boolean()).unwrap_or(false),
                running_pid: pid,
                last_exit: ex,
                user_added: false,
            });
        }
    }
    items.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    items
}

#[cfg(test)]
mod thread_tests {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

    /// the filter the collector applies: sysinfo lists threads as processes on Linux, and a page of 1,882 "processes" (ps -e says 461) is wrong
    #[test]
    fn threads_are_told_from_programs() {
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        let all = sys.processes().len();
        let programs = sys.processes().values().filter(|p| p.thread_kind().is_none()).count();
        assert!(programs >= 1, "at least this test is a program");
        assert!(programs <= all);
        if cfg!(target_os = "linux") && all > 50 {
            // on a real machine most of what sysinfo lists are threads
            assert!(programs < all, "{programs} of {all}: nothing was filtered");
        }
    }
}

#[cfg(test)]
mod demo_tests {
    use super::*;

    #[test]
    fn demo_names_hide_what_runs_but_keep_the_system_and_the_kernel() {
        let (n, e, _) = demo_rename("Setup.tmp".into(), "/home/h/Games/Setup.tmp".into(), String::new());
        assert!(!n.contains("Setup") && e == format!("/usr/bin/{n}"), "{n} {e}");
        assert_eq!(demo_rename("kworker/1:1".into(), String::new(), String::new()).0, "kworker/1:1");
        assert_eq!(demo_rename("systemd".into(), "/usr/lib/systemd/systemd".into(), String::new()).0, "systemd");
        assert_eq!(demo_rename("Setup.tmp".into(), "/x/Setup.tmp".into(), String::new()).0, demo_rename("Setup.tmp".into(), "/y/Setup.tmp".into(), String::new()).0, "the same name always maps to the same stand-in");
    }
}

#[cfg(all(test, target_os = "linux"))]
mod refresh_tests {
    use super::*;

    fn list_pids() -> Vec<sysinfo::Pid> {
        std::fs::read_dir("/proc").unwrap().filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().and_then(|n| n.parse::<usize>().ok())).map(sysinfo::Pid::from).collect()
    }

    /// refreshing by program number (no thread reads) still sees new programs, forgets ended ones, and lists programs, not threads
    #[test]
    fn refreshing_by_program_number_tracks_starts_and_ends_and_skips_threads() {
        let pk = ProcessRefreshKind::nothing().with_cpu().with_memory();
        let mut sys = System::new();
        refresh_programs(&mut sys, &list_pids(), pk);
        let before = sys.processes().len();
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let cpid = sysinfo::Pid::from(child.id() as usize);
        refresh_programs(&mut sys, &list_pids(), pk);
        assert!(sys.process(cpid).is_some(), "a program that started is seen");
        assert!(sys.processes().len() >= before, "and the list did not shrink");
        child.kill().unwrap();
        child.wait().unwrap();
        refresh_programs(&mut sys, &list_pids(), pk);
        assert!(sys.process(cpid).is_none(), "a program that ended is forgotten");
        let programs = list_pids().len();
        assert!(sys.processes().len() <= programs + 5, "about one entry per program ({} entries for {} programs), not one per thread", sys.processes().len(), programs);
    }
}
