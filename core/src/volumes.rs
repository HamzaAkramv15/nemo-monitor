//! Which of the mounted volumes a person should see as "their drives": their own storage (the main drive, a data disk, a USB stick), as opposed to the
//! boot and EFI partitions the system keeps for itself, and virtual mounts (portals, loop devices, tmpfs) that have no size at all.

use crate::data::DiskInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// the person's storage: the main drive, other disks, removable drives
    User,
    /// real, but the system's own (boot, EFI, recovery): technical levels show it, beginners do not
    System,
    /// not storage: a virtual filesystem, a loop device, a mount with no capacity
    Pseudo,
}

const VIRTUAL_FS: &[&str] = &["tmpfs", "devtmpfs", "overlay", "squashfs", "ramfs", "proc", "sysfs", "cgroup", "cgroup2", "efivarfs", "tracefs", "debugfs", "securityfs", "configfs", "pstore", "bpf", "autofs", "binfmt_misc", "mqueue", "hugetlbfs", "fusectl", "nsfs", "devpts", "rpc_pipefs"];

pub fn classify(d: &DiskInfo) -> Class {
    let fs = d.fs.to_lowercase();
    let mount = d.mount.as_str();
    if d.total == 0
        || VIRTUAL_FS.contains(&fs.as_str())
        || fs.starts_with("fuse.portal")
        || fs.starts_with("fuse.gvfs")
        || d.name.starts_with("/dev/loop")
        || d.name == "portal"
        || mount.starts_with("/snap/")
        || mount.starts_with("/var/lib/snapd")
        || (mount.starts_with("/run/user/") && !mount.starts_with("/run/media"))
        || mount.starts_with("/sys")
        || mount.starts_with("/proc")
        || mount.starts_with("/dev")
    {
        return Class::Pseudo;
    }
    if mount == "/boot" || mount.starts_with("/boot/") || mount == "/efi" || mount.starts_with("/efi/") || mount == "/sysroot" || mount.starts_with("/recovery") {
        return Class::System;
    }
    Class::User
}

/// the volumes to show at a level: beginner the person's own; technical those and the system's own; advanced everything that has a capacity
pub fn visible<'a>(disks: &'a [DiskInfo], show_system: bool, show_pseudo: bool) -> Vec<&'a DiskInfo> {
    disks
        .iter()
        .filter(|d| match classify(d) {
            Class::User => true,
            Class::System => show_system,
            Class::Pseudo => show_pseudo,
        })
        .collect()
}

/// a name a person recognises: the main drive, a removable drive by its label, otherwise the device
pub fn friendly_name(d: &DiskInfo) -> String {
    if d.mount == "/" {
        return "Main drive".to_string();
    }
    if d.mount == "/home" {
        return "Home".to_string();
    }
    for pre in ["/run/media/", "/media/", "/mnt/"] {
        if let Some(rest) = d.mount.strip_prefix(pre) {
            let label = rest.rsplit('/').next().unwrap_or(rest);
            if !label.is_empty() {
                return label.to_string();
            }
        }
    }
    if d.name.is_empty() { d.mount.clone() } else { d.name.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(name: &str, mount: &str, fs: &str, total: u64, removable: bool) -> DiskInfo {
        DiskInfo { name: name.into(), mount: mount.into(), fs: fs.into(), total, avail: total / 2, removable, kind: String::new() }
    }

    #[test]
    fn the_persons_drives_are_kept_and_the_systems_own_and_virtual_ones_are_not() {
        let g = 1u64 << 30;
        let all = vec![
            disk("/dev/nvme0n1p7", "/", "btrfs", 500 * g, false),
            disk("/dev/nvme0n1p6", "/boot", "ext4", 2 * g, false),
            disk("/dev/nvme0n1p1", "/boot/efi", "vfat", g / 5, false),
            disk("portal", "/run/user/1000/doc", "fuse.portal", 0, false),
            disk("/dev/loop3", "/var/lib/snapd/snap/core/1", "squashfs", 90 << 20, false),
            disk("tmpfs", "/run/user/1000", "tmpfs", 3 * g, false),
            disk("/dev/sda1", "/run/media/h/BACKUP", "exfat", 1000 * g, true),
            disk("/dev/sdb1", "/mnt/data", "ext4", 2000 * g, false),
        ];
        let beginner: Vec<&str> = visible(&all, false, false).iter().map(|d| d.mount.as_str()).collect();
        assert_eq!(beginner, ["/", "/run/media/h/BACKUP", "/mnt/data"], "a USB drive and a data disk stay; boot, EFI, portal, loop and tmpfs go");
        let technical: Vec<&str> = visible(&all, true, false).iter().map(|d| d.mount.as_str()).collect();
        assert!(technical.contains(&"/boot") && technical.contains(&"/boot/efi") && !technical.contains(&"/run/user/1000/doc"));
        assert_eq!(visible(&all, true, true).len(), all.len());
        assert_eq!(classify(&all[3]), Class::Pseudo, "no capacity: not a drive");
    }

    #[test]
    fn names_are_ones_a_person_knows() {
        assert_eq!(friendly_name(&disk("/dev/nvme0n1p7", "/", "btrfs", 1, false)), "Main drive");
        assert_eq!(friendly_name(&disk("/dev/sda1", "/run/media/h/BACKUP", "exfat", 1, true)), "BACKUP");
        assert_eq!(friendly_name(&disk("/dev/sdb1", "/mnt/data", "ext4", 1, false)), "data");
        assert_eq!(friendly_name(&disk("/dev/sdc1", "/srv", "xfs", 1, false)), "/dev/sdc1");
    }
}
