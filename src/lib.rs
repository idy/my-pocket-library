//! My Pocket Library's logic, kept apart from the UI so it can be tested without a
//! display: the library folder and its format, content IDs, the library
//! index, reading progress, settings, the TF2 card, and the players and PDF
//! renderer it loads at run time.

pub mod anim;
pub mod art;
pub mod gst;
pub mod i18n;
pub mod id;
pub mod images;
pub mod index;
pub mod library;
pub mod mp3;
pub mod natural;
pub mod online;
pub mod pdf;
pub mod places;
pub mod power;
pub mod progress;
pub mod settings;
pub mod srt;
pub mod volume;

use std::path::{Path, PathBuf};

/// Where My Pocket Library keeps the profile's files: `GIZLET_SAVE_DIR`, or `./save`.
pub fn save_dir() -> PathBuf {
    std::env::var_os("GIZLET_SAVE_DIR").map(Into::into).unwrap_or_else(|| "save".into())
}

/// Seconds since the Unix epoch.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Replaces `to` with `from` atomically where the OS supports it. Unlike
/// `std::fs::rename`, this overwrites an existing destination file on Windows.
pub fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
        extern "system" {
            fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
        }
        let src: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
        let dst: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
        let ok = unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) };
        if ok != 0 {
            return Ok(());
        }
        return Err(std::io::Error::last_os_error());
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
}
