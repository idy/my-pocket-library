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

/// Where My Pocket Library stores its synced online catalogue and downloaded
/// media: `$GIZLET_SAVE_DIR/library`.
pub fn library_root(save: &Path) -> PathBuf {
    my_pocket_core::library_root(save, None)
}
