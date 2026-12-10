//! The online catalogue and its downloads, backed by `my_pocket_core::catalog`.
//!
//! The catalogue, `pocket-dir.json`, describes the whole online library as
//! a list of folders (see `tools/publish-library.py`). Syncing writes each
//! folder's `.pocket-dir.json` and cover into `$GIZLET_SAVE_DIR/library/`
//! without deleting already-downloaded content.
//!
//! An album's episodes download one at a time, each into a hidden folder
//! beside it that is renamed into place once every file matches its
//! SHA-256, or all together from the album's pack, unpacked as it arrives.
//! An episode whose files the pack did not deliver whole is then fetched
//! on its own, so a pack cut off halfway keeps what it brought.

use crate::library::{Dir, DirExtra, Empty, Episode};
use my_pocket_core::catalog as core;
use std::path::Path;

pub use my_pocket_core::catalog::{
    free_space, never_synced, Downloads, Failure, Status, Step, Task, DESCRIPTOR, SYNCED,
};

pub const PROJECT: &str = "my-pocket-library";
pub const CATALOG_URL: &str = "https://pocketlibrary.cc/my-pocket-library/pocket-dir.json";

/// My Pocket Library's catalogue policy: hidden `.material.json` and
/// `.subtitles.srt` are allowed inside episodes, albums are marked with
/// `kind == "album"`, and packs can unpack whenever multiple episodes are
/// missing.
pub const POLICY: core::Policy = core::Policy {
    allow_hidden_files: &[".material.json", ".subtitles.srt"],
    pack_only_when_empty: false,
    auto_queue_outdated: false,
    required_kind: Some("album"),
};

type Result<T> = std::result::Result<T, Failure>;

/// The catalogue to sync: `SHELF_CATALOG`, else the configured one, else
/// the official one on `pocketlibrary.cc`.
pub fn catalog_url(configured: Option<&str>) -> String {
    core::catalog_url(PROJECT, "SHELF_CATALOG", configured)
}

/// Syncs the catalogue at `url` into the library folder `root`, creating
/// what is missing and updating descriptions and covers. Returns how many
/// folders the catalogue holds.
pub fn sync(url: &str, root: &Path, now: i64) -> Result<usize> {
    core::sync::<DirExtra, Empty>(url, root, now, POLICY)
}

/// Whether this edition of the episode is complete.
pub fn installed(album: &Path, episode: &Episode) -> bool {
    core::installed(album, episode, POLICY)
}

/// Downloads one episode of the album at `album`, file by file.
pub fn install_episode(album: &Path, episode: &Episode, progress: &dyn Fn(Step)) -> Result<()> {
    core::install_episode(album, episode, POLICY, progress)
}

/// Installs every episode of the album at `album` not there yet: from its
/// pack, then one by one for any the pack did not bring.
pub fn install_album(album: &Path, info: &Dir, progress: &dyn Fn(Step)) -> Result<()> {
    core::install_collection(album, info, POLICY, progress)
}

/// Starts the background download thread configured with [`POLICY`].
pub fn start_downloads() -> Downloads {
    Downloads::start::<DirExtra, Empty>(POLICY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Pack, RemoteFile};
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::path::PathBuf;

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shelf-online-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A site holding two episodes of one album and its pack, and its catalogue.
    fn site(dir: &Path, pack_episodes: &[&str]) -> String {
        fs::create_dir_all(dir.join("files")).unwrap();
        let mut episodes = Vec::new();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (k, name) in ["001 One", "002 Two"].iter().enumerate() {
            let audio = format!("audio {k}").repeat(1000).into_bytes();
            let srt = format!("1\n00:00:00,000 --> 00:00:01,000\nLine {k}\n").into_bytes();
            let mut files = Vec::new();
            for (file, bytes) in [(format!("{name}.mp3"), &audio), (".subtitles.srt".to_string(), &srt)] {
                let digest = sha(bytes);
                fs::write(dir.join("files").join(&digest), bytes).unwrap();
                files.push(RemoteFile {
                    name: file.clone(),
                    url: format!("files/{digest}"),
                    sha256: digest,
                    size: bytes.len() as u64,
                });
                if pack_episodes.contains(name) {
                    let mut header = tar::Header::new_gnu();
                    header.set_size(bytes.len() as u64);
                    header.set_mode(0o644);
                    header.set_cksum();
                    tar.append_data(&mut header, format!("{name}/{file}"), bytes.as_slice()).unwrap();
                }
            }
            episodes.push(Episode { dir: name.to_string(), title: name.to_string(), files, extra: Empty {} });
        }
        let packed = tar.into_inner().unwrap().finish().unwrap();
        fs::write(dir.join("pack.tar.gz"), &packed).unwrap();
        let pack =
            Pack { url: "pack.tar.gz".into(), sha256: sha(&packed), size: packed.len() as u64, installed_size: 0 };
        let cover = b"not really a jpeg";
        fs::write(dir.join("files/cover.jpg"), cover).unwrap();
        let catalog = serde_json::json!({
            "version": 1,
            "catalog": "c1",
            "nodes": [
                {"path": "en", "kind": "section", "order": 2, "title": {"en": "English"},
                 "description": {"en": "English stories"},
                 "cover": {"url": "files/cover.jpg", "sha256": sha(cover), "size": cover.len()}},
                {"path": "en/../escape", "kind": "section"},
                {"path": "en/book", "kind": "album", "title": {"en": "Book"}, "episodes": episodes, "pack": pack},
            ]
        });
        fs::write(dir.join("pocket-dir.json"), catalog.to_string()).unwrap();
        format!("file://{}", dir.join("pocket-dir.json").to_string_lossy().replace('\\', "/"))
    }

    #[test]
    fn default_catalog_url_targets_pocketlibrary() {
        assert_eq!(core::default_catalog_url(PROJECT), CATALOG_URL);
        assert_eq!(CATALOG_URL, "https://pocketlibrary.cc/my-pocket-library/pocket-dir.json");
    }

    #[test]
    fn syncs_folders_without_removing_anything() {
        let base = temp("sync");
        let url = site(&base.join("site"), &["001 One", "002 Two"]);
        let root = base.join("library");
        fs::create_dir_all(root.join("en/mine")).unwrap();
        fs::write(root.join("en/mine/song.mp3"), b"x").unwrap();
        assert!(never_synced(&root));
        assert_eq!(sync(&url, &root, 7), Ok(2));
        assert!(!never_synced(&root));
        assert!(root.join("en/cover.jpg").is_file());
        assert!(root.join("en/mine/song.mp3").is_file(), "what was there stays");
        assert!(!base.join("escape").exists() && !root.join("escape").exists());
        let en: Dir = serde_json::from_str(&fs::read_to_string(root.join("en/.pocket-dir.json")).unwrap()).unwrap();
        assert_eq!(en.extra.description.get("en").map(String::as_str), Some("English stories"));
        let info: Dir =
            serde_json::from_str(&fs::read_to_string(root.join("en/book/.pocket-dir.json")).unwrap()).unwrap();
        assert_eq!(info.episodes.len(), 2);
        assert!(info.episodes[0].files[0].url.starts_with("file://"), "URLs are made whole");
        assert!(info.pack.unwrap().url.ends_with("/pack.tar.gz"));
        assert_eq!(sync(&url, &root, 8), Ok(2), "a second sync changes nothing that matters");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn installs_from_a_pack_and_fills_in_what_it_lacks() {
        let base = temp("pack");
        // The pack holds only the first episode, as if it were cut short.
        let url = site(&base.join("site"), &["001 One"]);
        let root = base.join("library");
        sync(&url, &root, 1).unwrap();
        let album = root.join("en/book");
        let info: Dir = serde_json::from_str(&fs::read_to_string(album.join(".pocket-dir.json")).unwrap()).unwrap();
        let (moved, settled) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let step = |s: Step| match s {
            Step::Bytes(n) => moved.set(moved.get() + n),
            Step::Settled => settled.set(settled.get() + 1),
        };
        install_album(&album, &info, &step).unwrap();
        assert!(info.episodes.iter().all(|e| installed(&album, e)));
        assert!(moved.get() > 0);
        assert_eq!(settled.get(), 2, "one from the pack, one on its own");
        assert!(!album.join(".pack.part").exists());
        let names: Vec<String> =
            fs::read_dir(&album).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".part")), "{names:?}");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn refuses_an_episode_that_does_not_match() {
        let base = temp("bad");
        let url = site(&base.join("site"), &[]);
        let root = base.join("library");
        sync(&url, &root, 1).unwrap();
        let album = root.join("en/book");
        let info: Dir = serde_json::from_str(&fs::read_to_string(album.join(".pocket-dir.json")).unwrap()).unwrap();
        let mut episode = info.episodes[0].clone();
        episode.files[0].sha256 = "0".repeat(64);
        assert!(matches!(install_episode(&album, &episode, &|_| {}), Err(Failure::Broken(_))));
        assert!(!album.join(&episode.dir).exists(), "nothing half-made is left in place");
        install_episode(&album, &info.episodes[1], &|_| {}).unwrap();
        assert!(installed(&album, &info.episodes[1]));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn replaces_unmanaged_directory_atomically_and_rejects_non_dir() {
        let base = temp("managed-episode");
        let url = site(&base.join("site"), &[]);
        let root = base.join("library");
        sync(&url, &root, 1).unwrap();
        let album = root.join("en/book");
        let info: Dir = serde_json::from_str(&fs::read_to_string(album.join(".pocket-dir.json")).unwrap()).unwrap();

        // An existing stale directory in the app-managed library root is replaced atomically.
        let ep0 = &info.episodes[0];
        let stale = album.join(&ep0.dir);
        fs::create_dir(&stale).unwrap();
        fs::write(stale.join(&ep0.files[0].name), b"stale").unwrap();
        install_episode(&album, ep0, &|_| {}).unwrap();
        assert!(installed(&album, ep0));
        assert!(!album.join(format!(".{}.pocket-previous", ep0.dir)).exists());

        // A regular file standing where an episode directory belongs is still rejected.
        let ep1 = &info.episodes[1];
        fs::write(album.join(&ep1.dir), b"not a directory").unwrap();
        assert!(matches!(install_episode(&album, ep1, &|_| {}), Err(Failure::Broken(_))));
        fs::remove_dir_all(base).unwrap();
    }
}
