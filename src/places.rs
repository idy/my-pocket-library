//! Where the library can be: the TF2 card where it is mounted, or a folder
//! the user picks. The TF2 card is a mounted filesystem on an MMC disk other
//! than the one holding the root filesystem. Gizlet OS mounts it at
//! /media/tf2, which wins when several mounts qualify.
//!
//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center),
//! Copyright (c) 2026 gizlet, under the MIT License; see NOTICE.md.

use std::path::{Path, PathBuf};

pub const TF2_MOUNT: &str = "/media/tf2";

#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    /// `MAJOR:MINOR` of the mounted device.
    pub device: String,
    pub target: PathBuf,
}

/// Mount points in /proc/self/mountinfo escape space, tab, newline and
/// backslash as octal.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() && bytes[i + 1..i + 4].iter().all(|b| (b'0'..=b'7').contains(b)) {
            out.push(u8::from_str_radix(&field[i + 1..i + 4], 8).unwrap_or(b'?'));
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            Some(Mount { device: fields.get(2)?.to_string(), target: unescape(fields.get(4)?).into() })
        })
        .collect()
}

/// Picks the TF2 mount. `disk_of` names the disk holding a `MAJOR:MINOR`
/// device (`mmcblk1` for `mmcblk1p1`), or nothing for virtual filesystems.
pub fn find_tf2(mounts: &[Mount], disk_of: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let root = mounts.iter().find(|m| m.target == Path::new("/")).and_then(|m| disk_of(&m.device));
    let mut found: Option<PathBuf> = None;
    for m in mounts {
        let Some(disk) = disk_of(&m.device) else { continue };
        if !disk.starts_with("mmcblk") || Some(&disk) == root.as_ref() {
            continue;
        }
        if m.target == Path::new(TF2_MOUNT) {
            return Some(m.target.clone());
        }
        if found.is_none() {
            found = Some(m.target.clone());
        }
    }
    found
}

/// The disk holding a `MAJOR:MINOR` block device, from sysfs under `sys`.
pub fn sys_disk_of(sys: &Path, device: &str) -> Option<String> {
    let mut path = std::fs::canonicalize(sys.join("dev/block").join(device)).ok()?;
    if path.join("partition").is_file() {
        path.pop();
    }
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// The TF2 card's mount point, if it is mounted. `SHELF_MOUNTINFO` and
/// `SHELF_SYSFS` replace /proc/self/mountinfo and /sys for tests; on a
/// computer, `SHELF_TF2` names a folder to treat as the card.
pub fn detect_tf2() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SHELF_TF2") {
        return Some(PathBuf::from(dir)).filter(|p| p.is_dir());
    }
    let mountinfo = std::env::var_os("SHELF_MOUNTINFO").unwrap_or_else(|| "/proc/self/mountinfo".into());
    let sys = PathBuf::from(std::env::var_os("SHELF_SYSFS").unwrap_or_else(|| "/sys".into()));
    let text = std::fs::read_to_string(mountinfo).ok()?;
    find_tf2(&parse_mountinfo(&text), |device| sys_disk_of(&sys, device)).filter(|p| p.is_dir())
}

/// Subfolders of `dir`, without hidden ones, in natural order.
pub fn subfolders(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| crate::library::visible(n) && !n.contains(['\n', '\r']))
        .collect();
    crate::natural::sort(&mut names);
    names
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaceKind {
    Tf2,
    Home,
    Media,
    Mnt,
    Volume,
}

/// Where the folder picker starts.
pub fn places(tf2: Option<&Path>) -> Vec<(PlaceKind, PathBuf)> {
    let mut out = Vec::new();
    if let Some(tf2) = tf2 {
        out.push((PlaceKind::Tf2, tf2.to_path_buf()));
    }
    #[cfg(windows)]
    {
        if let Some(home) =
            std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).filter(|h| h.is_dir())
        {
            if tf2 != Some(home.as_path()) {
                out.push((PlaceKind::Home, home));
            }
        }
        extern "system" {
            fn GetLogicalDrives() -> u32;
        }
        let mask = unsafe { GetLogicalDrives() };
        for i in 0..26u32 {
            if (mask & (1 << i)) != 0 {
                let letter = (b'A' + i as u8) as char;
                let root = PathBuf::from(format!("{letter}:\\"));
                if root.is_dir() && tf2 != Some(root.as_path()) {
                    out.push((PlaceKind::Volume, root));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_dir()) {
            if tf2 != Some(home.as_path()) {
                out.push((PlaceKind::Home, home));
            }
        }
        if let Ok(entries) = std::fs::read_dir("/Volumes") {
            let mut vols: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_dir()
                        && std::fs::canonicalize(p).is_ok_and(|c| c != Path::new("/"))
                        && tf2 != Some(p.as_path())
                })
                .collect();
            vols.sort();
            for v in vols {
                out.push((PlaceKind::Volume, v));
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_dir()).unwrap_or_else(|| "/home".into());
        for (kind, path) in [(PlaceKind::Home, home), (PlaceKind::Media, "/media".into()), (PlaceKind::Mnt, "/mnt".into())]
        {
            if path.is_dir() && tf2 != Some(path.as_path()) {
                out.push((kind, path));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
21 1 179:2 / / ro,relatime shared:1 - squashfs /dev/root ro
31 21 179:3 /home /home rw,noatime shared:10 - ext4 /dev/mmcblk1p3 rw
40 21 179:33 / /media/tf2 rw,nosuid,nodev,noexec shared:20 - exfat /dev/mmcblk0p1 rw
41 21 179:34 / /media/my\\040books rw shared:21 - vfat /dev/mmcblk0p2 rw
";

    fn disk_of(device: &str) -> Option<String> {
        match device {
            "179:2" | "179:3" => Some("mmcblk1".into()),
            "179:33" | "179:34" => Some("mmcblk0".into()),
            _ => None,
        }
    }

    #[test]
    fn finds_tf2_and_not_the_system_card() {
        let mounts = parse_mountinfo(MOUNTINFO);
        assert_eq!(mounts[3].target, PathBuf::from("/media/my books"));
        assert_eq!(find_tf2(&mounts, disk_of), Some(PathBuf::from("/media/tf2")));
        let elsewhere: Vec<Mount> = mounts.iter().filter(|m| m.device != "179:33").cloned().collect();
        assert_eq!(find_tf2(&elsewhere, disk_of), Some(PathBuf::from("/media/my books")));
        let tf1_only: Vec<Mount> = mounts.iter().filter(|m| !m.device.starts_with("179:3")).cloned().collect();
        assert_eq!(find_tf2(&tf1_only, disk_of), None);
    }
}
