//! My Pocket Library's logic, kept apart from the UI so it can be tested without a
//! display: the library folder and its format, content IDs, the library
//! index, reading progress, settings, online catalogue syncing, and the
//! players and PDF renderer it loads at run time.

pub mod anim;
pub mod art;
pub mod gst;
pub mod i18n;
pub mod id;
pub mod index;
pub mod library;
pub mod mp3;
pub mod online;
pub mod pdf;
pub mod progress;
pub mod settings;
pub mod srt;

pub use my_pocket_core::{images, natural, now, power, replace_file, save_dir, volume};

use std::path::{Path, PathBuf};

/// Resolve the catalogue once so later syncs and resumed downloads always use
/// the same content area. Only the official catalogue can be shared.
pub struct Library {
    pub base: PathBuf,
    pub root: PathBuf,
    pub url: String,
}

impl Library {
    pub fn open(save: &Path, configured: Option<&str>) -> std::io::Result<Self> {
        let url = online::catalog_url(configured);
        let base = my_pocket_core::content_dir(save, None, url == online::CATALOG_URL)?;
        let root = my_pocket_core::ensure_library_root(&base, None)?;
        Ok(Self { base, root, url })
    }
}
