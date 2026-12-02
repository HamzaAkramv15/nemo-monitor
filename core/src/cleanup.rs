//! Cleanup engine: finds big files, big folders, caches and exact duplicates, and moves
//! things to the Trash safely. Nothing here ever deletes permanently.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum FileKind {
    Video,
    Image,
    Audio,
    Archive,
    DiskImage,
    Document,
    Code,
    Installer,
    Package,
    Other,
}

impl FileKind {
    pub const ALL: [FileKind; 10] = [FileKind::Video, FileKind::Image, FileKind::Audio, FileKind::Archive, FileKind::DiskImage, FileKind::Document, FileKind::Code, FileKind::Installer, FileKind::Package, FileKind::Other];
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Video => "Videos",
            FileKind::Image => "Images",
            FileKind::Audio => "Audio",
            FileKind::Archive => "Archives",
            FileKind::DiskImage => "Disk images",
            FileKind::Document => "Documents",
            FileKind::Code => "Code & data",
            FileKind::Installer => "Installers",
            FileKind::Package => "App libraries",
            FileKind::Other => "Other",
        }
    }
}

pub fn kind_of(ext: &str) -> FileKind {
    match ext.to_lowercase().as_str() {
        "mp4" | "mov" | "mkv" | "avi" | "m4v" | "webm" | "wmv" | "flv" | "mpg" | "mpeg" => FileKind::Video,
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "tiff" | "tif" | "raw" | "cr2" | "nef" | "psd" | "bmp" | "webp" | "svg" => FileKind::Image,
        "mp3" | "m4a" | "wav" | "flac" | "aac" | "aiff" | "ogg" => FileKind::Audio,
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" => FileKind::Archive,
        "dmg" | "iso" | "img" | "sparsebundle" | "vhd" | "vmdk" => FileKind::DiskImage,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pages" | "numbers" | "key" | "txt" | "rtf" | "md" | "csv" => FileKind::Document,
        "rs" | "js" | "ts" | "py" | "swift" | "c" | "cpp" | "h" | "java" | "json" | "xml" | "log" | "sql" | "db" | "sqlite" | "html" | "css" => FileKind::Code,
        "pkg" | "app" | "exe" | "msi" | "deb" | "rpm" => FileKind::Installer,
        "photoslibrary" | "imovielibrary" | "fcpbundle" | "tvlibrary" | "musiclibrary" => FileKind::Package,
        _ => FileKind::Other,
    }
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: u64,
    pub kind: FileKind,
    pub inode: u64,
}

impl FileEntry {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
    pub fn folder(&self) -> String {
        self.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub struct DupGroup {
    pub size: u64,
    pub files: Vec<FileEntry>,
    pub fingerprint: String,
}

impl DupGroup {
    pub fn wasted(&self) -> u64 {
        self.size * (self.files.len() as u64 - 1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CacheAction {
    Trash,
    ContentsToTrash,
    InfoOnly,
}

#[derive(Clone, Debug)]
pub struct CacheItem {
    pub label: String,
    pub path: PathBuf,
    pub size: u64,
    pub note: String,
    pub safe: bool,
    pub action: CacheAction,
}

#[derive(Clone, Default)]
pub struct ScanOptions {
    pub min_size: u64,
    pub dup_min: u64,
    pub include_hidden: bool,
}

#[derive(Default)]
pub struct ScanState {
    pub running: bool,
    pub done: bool,
    pub stage: String,
    pub files_seen: u64,
    pub bytes_seen: u64,
    pub current: String,
    pub files: Vec<FileEntry>,
    pub folders: Vec<(PathBuf, u64)>,
    pub dups: Vec<DupGroup>,
    pub caches: Vec<CacheItem>,
    pub skipped: u64,
    pub elapsed: f32,
    pub cancelled: bool,
}

pub type ScanRef = Arc<Mutex<ScanState>>;

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| "/".into()))
}

fn epoch(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(unix)]
fn inode(m: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    m.ino() ^ (m.dev() << 40)
}
#[cfg(not(unix))]
fn inode(_m: &std::fs::Metadata) -> u64 {
    0
}

const PACKAGE_EXTS: &[&str] = &["app", "photoslibrary", "imovielibrary", "fcpbundle", "sparsebundle", "tvlibrary", "musiclibrary", "framework", "bundle"];

fn skip_dir(name: &str, include_hidden: bool) -> bool {
    if matches!(name, "Library" | ".Trash" | ".git" | ".Spotlight-V100" | ".fseventsd" | ".DocumentRevisions-V100" | ".TemporaryItems" | "AppData") {
        return true;
    }
    name.starts_with('.') && !include_hidden
}

/// Total size of a directory tree (symlinks are not followed).
pub fn dir_size(p: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(m) = e.metadata() {
                total += m.len();
            }
        }
    }
    total
}

fn cache_candidates() -> Vec<(String, PathBuf, String, bool, CacheAction)> {
    let h = home();
    let mut v: Vec<(String, PathBuf, String, bool, CacheAction)> = Vec::new();
    if cfg!(target_os = "macos") {
        v.push(("Trash".into(), h.join(".Trash"), "Already in the Trash. Empty it from Finder to actually free the space.".into(), false, CacheAction::InfoOnly));
        v.push(("App logs".into(), h.join("Library/Logs"), "Old log files. Safe to clear.".into(), true, CacheAction::ContentsToTrash));
        v.push(("Xcode build files".into(), h.join("Library/Developer/Xcode/DerivedData"), "Rebuilt automatically the next time you build.".into(), true, CacheAction::ContentsToTrash));
        v.push(("Xcode simulators cache".into(), h.join("Library/Developer/CoreSimulator/Caches"), "Regenerated on demand.".into(), true, CacheAction::ContentsToTrash));
        v.push(("iPhone / iPad backups".into(), h.join("Library/Application Support/MobileSync/Backup"), "Old device backups. Review: deleting them removes those backups for good.".into(), false, CacheAction::ContentsToTrash));
        v.push(("Xcode device support".into(), h.join("Library/Developer/Xcode/iOS DeviceSupport"), "Symbols for old iOS versions. Re-downloaded when a device connects.".into(), false, CacheAction::ContentsToTrash));
        v.push(("Homebrew downloads".into(), h.join("Library/Caches/Homebrew"), "Downloaded installers.".into(), true, CacheAction::ContentsToTrash));
    }
    v.push(("npm cache".into(), h.join(".npm/_cacache"), "Downloaded packages; re-downloaded when needed.".into(), true, CacheAction::ContentsToTrash));
    v.push(("Cargo downloads".into(), h.join(".cargo/registry/cache"), "Downloaded crates; re-downloaded when needed.".into(), true, CacheAction::ContentsToTrash));
    v.push(("Gradle cache".into(), h.join(".gradle/caches"), "Build cache; rebuilt when needed.".into(), true, CacheAction::ContentsToTrash));
    if cfg!(target_os = "linux") {
        v.push(("Trash".into(), h.join(".local/share/Trash/files"), "Already in the Trash. Empty it from the file manager to actually free the space.".into(), false, CacheAction::InfoOnly));
        v.push(("User cache".into(), h.join(".cache"), "Application caches.".into(), true, CacheAction::ContentsToTrash));
        v.push(("Thumbnails".into(), h.join(".cache/thumbnails"), "Small previews of your pictures; made again when needed.".into(), true, CacheAction::ContentsToTrash));
        v.push(("Steam shader cache".into(), h.join(".local/share/Steam/steamapps/shadercache"), "Compiled shaders of your games; rebuilt on the next launch (the first minutes after may stutter).".into(), true, CacheAction::ContentsToTrash));
        v.push(("Pip downloads".into(), h.join(".cache/pip"), "Downloaded Python packages; downloaded again when needed.".into(), true, CacheAction::ContentsToTrash));
    }
    if cfg!(target_os = "windows") {
        if let Ok(l) = std::env::var("LOCALAPPDATA") {
            v.push(("Temporary files".into(), PathBuf::from(l).join("Temp"), "Temporary files from apps.".into(), true, CacheAction::ContentsToTrash));
        }
    }
    v
}

fn find_caches(st: &ScanRef) -> Vec<CacheItem> {
    let mut out = Vec::new();
    let h = home();
    // Each app's cache folder separately, so the user can clear one app at a time.
    if cfg!(target_os = "macos") {
        let base = h.join("Library/Caches");
        if let Ok(rd) = std::fs::read_dir(&base) {
            let mut subs: Vec<CacheItem> = Vec::new();
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_dir() || p.file_name().map(|n| n == "Homebrew").unwrap_or(false) {
                    continue;
                }
                let size = dir_size(&p);
                if size >= 20 * 1_048_576 {
                    subs.push(CacheItem { label: format!("{} cache", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), path: p, size, note: "Temporary files the app rebuilds. Close the app first.".into(), safe: true, action: CacheAction::Trash });
                }
                if let Ok(mut s) = st.lock() {
                    s.current = base.to_string_lossy().into();
                }
            }
            subs.sort_by_key(|c| std::cmp::Reverse(c.size));
            out.extend(subs.into_iter().take(15));
        }
    }
    for (label, path, note, safe, action) in cache_candidates() {
        if path.exists() {
            let size = dir_size(&path);
            if size > 1_048_576 {
                out.push(CacheItem { label, path, size, note, safe, action });
            }
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.size));
    out
}

pub fn start(state: &ScanRef, opts: ScanOptions, cancel: Arc<AtomicBool>) {
    {
        let mut s = state.lock().unwrap();
        *s = ScanState { running: true, stage: "Starting".into(), ..Default::default() };
    }
    cancel.store(false, Ordering::Relaxed);
    let st = state.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let root = home();
        let mut files: Vec<FileEntry> = Vec::new();
        let mut dir_sizes: HashMap<PathBuf, u64> = HashMap::new();
        let mut pkg_sizes: HashMap<PathBuf, (u64, u64)> = HashMap::new();
        let mut dup_cands: Vec<FileEntry> = Vec::new();
        let (mut seen, mut bytes_seen, mut skipped) = (0u64, 0u64, 0u64);

        // stack item: (dir, depth, package root, in "noise" folder such as node_modules)
        let mut stack: Vec<(PathBuf, usize, Option<PathBuf>, bool)> = vec![(root.clone(), 0, None, false)];
        while let Some((dir, depth, pkg, noise)) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let rd = match std::fs::read_dir(&dir) {
                Ok(r) => r,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                let path = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if ft.is_dir() {
                    if depth == 0 && skip_dir(&name, opts.include_hidden) {
                        continue;
                    }
                    if depth > 0 && matches!(name.as_str(), ".git" | ".Trash") {
                        continue;
                    }
                    if depth > 0 && name.starts_with('.') && !opts.include_hidden {
                        continue;
                    }
                    let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
                    let new_pkg = if pkg.is_none() && PACKAGE_EXTS.contains(&ext.as_str()) { Some(path.clone()) } else { pkg.clone() };
                    let new_noise = noise || name == "node_modules" || name == "target" && dir.join("Cargo.toml").exists();
                    stack.push((path, depth + 1, new_pkg, new_noise));
                    continue;
                }
                let Ok(m) = e.metadata() else { continue };
                let size = m.len();
                seen += 1;
                bytes_seen += size;
                // attribute to ancestors (depth <= 4 below home) for the folder view
                let mut anc = path.parent();
                let mut hops = 0;
                while let Some(a) = anc {
                    if a == root || hops > 4 {
                        break;
                    }
                    hops += 1;
                    anc = a.parent();
                }
                let mut cur = path.parent();
                let mut chain: Vec<&Path> = Vec::new();
                while let Some(a) = cur {
                    if a == root {
                        break;
                    }
                    chain.push(a);
                    cur = a.parent();
                }
                chain.reverse();
                for a in chain.iter().take(4) {
                    *dir_sizes.entry(a.to_path_buf()).or_default() += size;
                }
                if let Some(p) = &pkg {
                    let e = pkg_sizes.entry(p.clone()).or_insert((0, 0));
                    e.0 += size;
                    e.1 = e.1.max(epoch(m.modified()));
                } else if !noise {
                    let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
                    let fe = FileEntry { path: path.clone(), size, modified: epoch(m.modified()), kind: kind_of(ext), inode: inode(&m) };
                    if size >= opts.dup_min {
                        dup_cands.push(fe.clone());
                    }
                    if size >= opts.min_size && files.len() < 300_000 {
                        files.push(fe);
                    }
                }
                if seen % 4000 == 0 {
                    if let Ok(mut s) = st.lock() {
                        s.files_seen = seen;
                        s.bytes_seen = bytes_seen;
                        s.stage = "Looking through your files".into();
                        s.current = dir.to_string_lossy().into_owned();
                        s.elapsed = t0.elapsed().as_secs_f32();
                    }
                }
            }
        }
        for (p, (size, modified)) in pkg_sizes {
            if size >= opts.min_size {
                let kind = kind_of(p.extension().and_then(|x| x.to_str()).unwrap_or(""));
                files.push(FileEntry { path: p, size, modified, kind, inode: 0 });
            }
        }
        files.sort_by_key(|f| std::cmp::Reverse(f.size));
        let mut folders: Vec<(PathBuf, u64)> = dir_sizes.into_iter().collect();
        folders.sort_by_key(|f| std::cmp::Reverse(f.1));
        folders.truncate(2000);
        if let Ok(mut s) = st.lock() {
            s.files = files;
            s.folders = folders;
            s.files_seen = seen;
            s.bytes_seen = bytes_seen;
            s.skipped = skipped;
            s.stage = "Finding caches".into();
        }
        let caches = find_caches(&st);
        if let Ok(mut s) = st.lock() {
            s.caches = caches;
            s.stage = "Comparing files to find duplicates".into();
        }
        let dups = find_duplicates(dup_cands, &st, &cancel);
        if let Ok(mut s) = st.lock() {
            s.dups = dups;
            s.running = false;
            s.done = true;
            s.cancelled = cancel.load(Ordering::Relaxed);
            s.elapsed = t0.elapsed().as_secs_f32();
            s.stage = "Done".into();
        }
    });
}

fn hash_bytes(seed: u64, buf: &[u8], h: &mut std::collections::hash_map::DefaultHasher) {
    seed.hash(h);
    buf.hash(h);
}

fn partial_hash(f: &FileEntry) -> Option<u64> {
    let mut fh = std::fs::File::open(&f.path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    f.size.hash(&mut h);
    let mut buf = vec![0u8; 65536];
    let n = fh.read(&mut buf).ok()?;
    buf[..n].hash(&mut h);
    if f.size > 131_072 {
        fh.seek(SeekFrom::End(-65536)).ok()?;
        let n = fh.read(&mut buf).ok()?;
        buf[..n].hash(&mut h);
    }
    Some(h.finish())
}

fn full_hash(f: &FileEntry, cancel: &AtomicBool) -> Option<String> {
    let mut fh = std::fs::File::open(&f.path).ok()?;
    let mut h1 = std::collections::hash_map::DefaultHasher::new();
    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let n = fh.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hash_bytes(0x9E37_79B9, &buf[..n], &mut h1);
        hash_bytes(0xC2B2_AE35, &buf[..n], &mut h2);
    }
    Some(format!("{:016x}{:016x}", h1.finish(), h2.finish()))
}

fn find_duplicates(cands: Vec<FileEntry>, st: &ScanRef, cancel: &AtomicBool) -> Vec<DupGroup> {
    // 1) group by size, ignoring hard links (same inode = same data, not a real duplicate)
    let mut by_size: HashMap<u64, Vec<FileEntry>> = HashMap::new();
    let mut seen_inodes: HashSet<u64> = HashSet::new();
    for f in cands {
        if f.inode != 0 && !seen_inodes.insert(f.inode) {
            continue;
        }
        by_size.entry(f.size).or_default().push(f);
    }
    let groups: Vec<Vec<FileEntry>> = by_size.into_values().filter(|g| g.len() > 1).collect();
    let total: usize = groups.iter().map(|g| g.len()).sum();
    let mut done = 0usize;
    let mut out: Vec<DupGroup> = Vec::new();
    for g in groups {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // 2) partial hash
        let mut by_part: HashMap<u64, Vec<FileEntry>> = HashMap::new();
        for f in g {
            done += 1;
            if let Some(ph) = partial_hash(&f) {
                by_part.entry(ph).or_default().push(f);
            }
        }
        if let Ok(mut s) = st.lock() {
            s.current = format!("{} of {} candidates compared", done, total);
        }
        // 3) full hash
        for (_, pg) in by_part.into_iter().filter(|(_, v)| v.len() > 1) {
            let mut by_full: HashMap<String, Vec<FileEntry>> = HashMap::new();
            for f in pg {
                if let Some(fp) = full_hash(&f, cancel) {
                    by_full.entry(fp).or_default().push(f);
                }
            }
            for (fp, mut files) in by_full.into_iter().filter(|(_, v)| v.len() > 1) {
                files.sort_by_key(|f| f.modified);
                out.push(DupGroup { size: files[0].size, files, fingerprint: fp });
            }
        }
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.wasted()));
    out
}

// ------------------------------------------------------------------ safe removal

const PROTECTED: &[&str] = &["Desktop", "Documents", "Downloads", "Movies", "Videos", "Music", "Pictures", "Library", "Applications", "Public", "Developer", "Templates"];

/// Linux: the places that hold keys, settings and mail. Nothing inside them is offered for the Trash, and the folders themselves never are
const PROTECTED_DOT: &[&str] = &[".ssh", ".gnupg", ".config", ".local", ".mozilla", ".thunderbird", ".password-store", ".var"];

/// Only ever allow moving things the user could reasonably own, never system or top-level folders.
pub fn safe_to_trash(p: &Path) -> Result<(), String> {
    let h = home();
    if !p.starts_with(&h) {
        return Err("Outside your home folder".into());
    }
    if p == h {
        return Err("That is your home folder".into());
    }
    if let Ok(rel) = p.strip_prefix(&h) {
        if rel.components().count() == 1 && PROTECTED.contains(&rel.to_string_lossy().as_ref()) {
            return Err("That is a standard folder".into());
        }
        // top-level dot folders with keys and settings: only their cache subfolders (".local/share/Trash" is not one) are ever touched through the cache list
        if let Some(first) = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_string()) {
            if PROTECTED_DOT.contains(&first.as_str()) && !(first == ".var" && rel.to_string_lossy().contains("/cache")) {
                return Err("Settings and keys live here".into());
            }
        }
        let rels = rel.to_string_lossy();
        if rels.starts_with("Library") && !(rels.starts_with("Library/Caches") || rels.starts_with("Library/Logs") || rels.starts_with("Library/Developer") || rels.starts_with("Library/Application Support/MobileSync")) {
            return Err("Protected part of Library".into());
        }
    }
    if p.to_string_lossy().contains(".app/Contents") {
        return Err("Inside an application".into());
    }
    if !p.exists() {
        return Err("No longer exists".into());
    }
    Ok(())
}

fn trash_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join(".Trash")
    } else {
        home().join(".local/share/Trash/files")
    }
}

/// Moves one item to the Trash (rename; never copies or deletes).
pub fn trash(p: &Path) -> Result<(), String> {
    safe_to_trash(p)?;
    if cfg!(target_os = "windows") {
        let script = format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{}','OnlyErrorDialogs','SendToRecycleBin')", p.display());
        return Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().map(|_| ()).map_err(|e| e.to_string());
    }
    let dir = trash_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("bad name")?;
    let mut dest = dir.join(&name);
    let mut n = 2;
    while dest.exists() {
        dest = dir.join(format!("{} ({})", name, n));
        n += 1;
    }
    // freedesktop Trash: a `.trashinfo` next to the file says where it came from, so a file manager can put it back
    let info = if cfg!(target_os = "linux") {
        let info_dir = dir.parent().map(|d| d.join("info")).ok_or("bad trash")?;
        std::fs::create_dir_all(&info_dir).map_err(|e| e.to_string())?;
        let f = info_dir.join(format!("{}.trashinfo", dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        std::fs::write(&f, trash_info(p, &local_now())).map_err(|e| e.to_string())?;
        Some(f)
    } else {
        None
    };
    std::fs::rename(p, &dest).map_err(|e| {
        if let Some(f) = &info {
            let _ = std::fs::remove_file(f);
        }
        format!("{}: {}", name, e)
    })
}

/// percent-encoded path as the Trash specification wants it (letters, digits and `/ - _ . ~` stay)
pub fn trash_path_encode(p: &str) -> String {
    p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{:02X}", b) }).collect()
}

/// the text of a `.trashinfo` file
pub fn trash_info(original: &Path, when: &str) -> String {
    format!("[Trash Info]\nPath={}\nDeletionDate={}\n", trash_path_encode(&original.to_string_lossy()), when)
}

fn local_now() -> String {
    Command::new("date").arg("+%Y-%m-%dT%H:%M:%S").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

pub fn reveal(p: &Path) {
    if cfg!(target_os = "macos") {
        let _ = Command::new("open").arg("-R").arg(p).spawn();
    } else if cfg!(target_os = "windows") {
        let _ = Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    } else {
        let _ = Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trash_info_follows_the_specification() {
        assert_eq!(trash_path_encode("/home/u/My file (1).txt"), "/home/u/My%20file%20%281%29.txt");
        assert_eq!(trash_path_encode("/home/u/ж.txt"), "/home/u/%D0%B6.txt");
        let t = trash_info(Path::new("/home/u/a b"), "2026-11-26T10:00:00");
        assert_eq!(t, "[Trash Info]\nPath=/home/u/a%20b\nDeletionDate=2026-11-26T10:00:00\n");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn keys_and_settings_are_never_offered_for_the_trash() {
        let h = home();
        for p in [".ssh/id_ed25519", ".gnupg", ".config/nemo/shell.json", ".local/share/keyrings", ".mozilla/firefox/x"] {
            assert!(safe_to_trash(&h.join(p)).is_err(), "{p}");
        }
    }

    #[test]
    fn refuses_unsafe_paths() {
        let h = home();
        assert!(safe_to_trash(&h).is_err(), "home folder itself");
        assert!(safe_to_trash(&h.join("Documents")).is_err(), "standard folder");
        assert!(safe_to_trash(&h.join("Library/Preferences/x.plist")).is_err(), "protected Library path");
        assert!(safe_to_trash(Path::new("/System/Library")).is_err(), "outside home");
        assert!(safe_to_trash(Path::new("/Applications/Safari.app")).is_err(), "outside home");
    }

    #[test]
    fn trash_moves_never_deletes() {
        let h = home();
        let p = h.join(format!("tasklens-test-{}.txt", std::process::id()));
        std::fs::write(&p, b"hello").unwrap();
        trash(&p).expect("trash should succeed");
        assert!(!p.exists(), "original is gone");
        let t = trash_dir().join(p.file_name().unwrap());
        assert!(t.exists(), "file is in the Trash, recoverable");
        let _ = std::fs::remove_file(t); // clean up our own test file
    }

    #[test]
    fn finds_duplicates_and_ignores_hard_links() {
        let d = std::env::temp_dir().join(format!("tasklens-dup-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let data = vec![7u8; 300_000];
        for n in ["a.bin", "b.bin"] {
            std::fs::write(d.join(n), &data).unwrap();
        }
        std::fs::write(d.join("c.bin"), vec![8u8; 300_000]).unwrap();
        std::fs::hard_link(d.join("a.bin"), d.join("a-link.bin")).unwrap();
        let mk = |n: &str| {
            let m = std::fs::metadata(d.join(n)).unwrap();
            FileEntry { path: d.join(n), size: m.len(), modified: 0, kind: FileKind::Other, inode: inode(&m) }
        };
        let cands = vec![mk("a.bin"), mk("b.bin"), mk("c.bin"), mk("a-link.bin")];
        let st: ScanRef = Arc::new(Mutex::new(ScanState::default()));
        let groups = find_duplicates(cands, &st, &AtomicBool::new(false));
        assert_eq!(groups.len(), 1, "one duplicate set (a and b); c differs; the hard link is not a duplicate");
        assert_eq!(groups[0].files.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
