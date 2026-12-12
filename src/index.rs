//! The library index, `library.jsonl` in the content folder: a header line with
//! the root, then one line per item. It can always be rebuilt from the
//! folder. A quick scan reuses a file's ID while its path, size and
//! modification time are unchanged; a full rebuild hashes every file again.
//!
//! Items whose files are gone from a present root stay in the index marked
//! `missing`, so their reading history keeps its title; the same file found
//! again, anywhere, brings its item back. When the root itself is absent (the
//! card is out), nothing is scanned and nothing is marked.

use crate::id::file_id;
use crate::library::{self, Dir, DirExt, Episode, Found, Kind, Meta, Track};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FILE: &str = "library.jsonl";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileRec {
    pub name: String,
    pub id: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The main file's content ID: the PDF, first page, first video or first track.
    pub id: String,
    pub kind: Kind,
    /// The folder relative to the root, with `/` between names.
    pub path: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Meta::is_empty")]
    pub meta: Meta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub videos: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// For an item with no cover or page of its own to show, the cover of
    /// the nearest folder above it that has one, relative to the item's
    /// folder (`../cover.jpg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_cover: Option<String>,
    pub auto_turn: bool,
    /// The item's subtitles and article, by file name, and whether it reads
    /// as that text rather than as pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub article: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub transcript: bool,
    /// From `.material.json`: its kind, tags and level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<String>,
    pub files: Vec<FileRec>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    /// When a scan last found it.
    pub seen: i64,
}

impl Meta {
    pub fn is_empty(&self) -> bool {
        *self == Meta::default()
    }
}

impl Entry {
    pub fn file_id(&self, name: &str) -> Option<&str> {
        self.files.iter().find(|f| f.name == name).map(|f| f.id.as_str())
    }

    pub fn file_name(&self, id: &str) -> Option<&str> {
        self.files.iter().find(|f| f.id == id).map(|f| f.name.as_str())
    }

    /// The tracks of a page, in part order.
    pub fn page_tracks(&self, page: u32) -> Vec<&Track> {
        self.tracks.iter().filter(|t| t.page == Some(page)).collect()
    }

    pub fn dir(&self, root: &Path) -> PathBuf {
        self.path.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Header {
    shelf: u32,
    root: String,
    scanned: i64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    folders: BTreeMap<String, FolderCover>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dirs: BTreeMap<String, Dir>,
}

#[derive(Serialize)]
struct HeaderRef<'a> {
    shelf: u32,
    root: &'a str,
    scanned: i64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    folders: &'a BTreeMap<String, FolderCover>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    dirs: &'a BTreeMap<String, Dir>,
}

/// A folder's own cover picture, for folders above items.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderCover {
    pub file: String,
    pub size: u64,
    pub mtime: i64,
}

impl FolderCover {
    /// Changes when the picture does, for caching what is drawn from it.
    pub fn stamp(&self) -> String {
        format!("{}-{}", self.size, self.mtime)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    pub root: PathBuf,
    pub scanned: i64,
    pub entries: Vec<Entry>,
    /// Covers of the folders above items, by folder path.
    pub folders: BTreeMap<String, FolderCover>,
    /// What folders say of themselves in `.pocket-dir.json`, by path.
    /// Shared via `Arc` so spawning background scans never deep-clones the full
    /// multi-megabyte catalogue on the UI thread.
    pub dirs: Arc<BTreeMap<String, Dir>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scan {
    Quick,
    Full,
}

#[derive(Debug, PartialEq)]
pub enum ScanError {
    /// The root folder is not there: the card is out or the folder is gone.
    Offline,
}

fn mtime(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        // An atomic replacement can have the same size and land within the
        // same second as the cached edition. Preserve subsecond precision.
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

impl Index {
    /// Only display cached entries from the selected shelf while the startup
    /// scan runs. A profile may still have an index from an older location.
    pub fn load_for(library: &crate::Library) -> Index {
        let index = Self::load(&library.base);
        if index.root == library.root {
            index
        } else {
            Index::default()
        }
    }

    pub fn load(base: &Path) -> Index {
        let Ok(text) = std::fs::read_to_string(base.join(FILE)) else { return Index::default() };
        let mut lines = text.lines();
        let Some(header) = lines.next().and_then(|l| serde_json::from_str::<Header>(l).ok()) else {
            return Index::default();
        };
        let entries = lines.filter_map(|l| serde_json::from_str::<Entry>(l).ok()).collect();
        Index {
            root: header.root.into(),
            scanned: header.scanned,
            entries,
            folders: header.folders,
            dirs: Arc::new(header.dirs),
        }
    }

    pub fn store(&self, base: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(base)?;
        let tmp = base.join(format!("{FILE}.new"));
        {
            let mut out = std::io::BufWriter::with_capacity(64 << 10, std::fs::File::create(&tmp)?);
            let root = self.root.to_string_lossy();
            let header = HeaderRef {
                shelf: 1,
                root: root.as_ref(),
                scanned: self.scanned,
                folders: &self.folders,
                dirs: &self.dirs,
            };
            serde_json::to_writer(&mut out, &header)?;
            out.write_all(b"\n")?;
            for entry in &self.entries {
                serde_json::to_writer(&mut out, entry)?;
                out.write_all(b"\n")?;
            }
            out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        }
        crate::replace_file(&tmp, &base.join(FILE))
    }

    pub fn present(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| !e.missing)
    }

    pub fn by_id(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id && !e.missing).or_else(|| self.entries.iter().find(|e| e.id == id))
    }

    /// The cover of the folder at `path`, or else of the nearest folder
    /// above it that has one, with the path of the folder it is in.
    pub fn folder_cover(&self, path: &str) -> Option<(&str, &FolderCover)> {
        let mut dir = path;
        loop {
            if let Some((k, f)) = self.folders.get_key_value(dir) {
                return Some((k.as_str(), f));
            }
            dir = dir.rsplit_once('/')?.0;
        }
    }

    /// Scans `root`, reusing what this index knows of it.
    pub fn scan(&self, root: &Path, mode: Scan, now: i64) -> Result<Index, ScanError> {
        self.scan_with_dirs(root, mode, now, true)
    }

    /// Scans `root`, optionally skipping `.pocket-dir.json` reads and reusing
    /// `self.dirs` when `refresh_dirs` is `false` (e.g. after episode downloads
    /// that only add episode folders without modifying catalogue descriptors).
    pub fn scan_with_dirs(&self, root: &Path, mode: Scan, now: i64, refresh_dirs: bool) -> Result<Index, ScanError> {
        if !root.is_dir() {
            return Err(ScanError::Offline);
        }
        let same_root = self.root == root;
        let read_dirs = refresh_dirs || !same_root || mode == Scan::Full || self.dirs.is_empty();
        let known: HashMap<(String, String), &FileRec> = if same_root && mode == Scan::Quick {
            self.entries
                .iter()
                .filter(|e| !e.missing)
                .flat_map(|e| e.files.iter().map(move |f| ((e.path.clone(), f.name.clone()), f)))
                .collect()
        } else {
            HashMap::new()
        };
        let mut entries = Vec::new();
        let tree = library::walk_all_with_dirs(root, read_dirs);
        for found in tree.items {
            if let Some(entry) = entry_for(root, found, &known, now) {
                entries.push(entry);
            }
        }
        let folders: BTreeMap<String, FolderCover> = tree
            .covers
            .into_iter()
            .filter_map(|(dir, file)| {
                let path = dir.split('/').fold(root.to_path_buf(), |p, part| p.join(part)).join(&file);
                let meta = std::fs::metadata(path).ok()?;
                Some((dir, FolderCover { file, size: meta.len(), mtime: mtime(&meta) }))
            })
            .collect();
        for e in &mut entries {
            let own = e.cover.is_some() || (!e.transcript && (e.pdf.is_some() || !e.pages.is_empty()));
            if own {
                continue;
            }
            let mut up = String::new();
            let mut dir = e.path.as_str();
            while let Some((parent, _)) = dir.rsplit_once('/') {
                up.push_str("../");
                dir = parent;
                if let Some(f) = folders.get(dir) {
                    e.shared_cover = Some(format!("{up}{}", f.file));
                    break;
                }
            }
        }
        if same_root {
            let found_ids: HashSet<String> = entries.iter().map(|e| e.id.clone()).collect();
            let mut kept: HashSet<String> = HashSet::new();
            for old in &self.entries {
                if !found_ids.contains(&old.id) && kept.insert(old.id.clone()) {
                    entries.push(Entry { missing: true, ..old.clone() });
                }
            }
        }
        let dirs = if read_dirs { Arc::new(tree.dirs) } else { Arc::clone(&self.dirs) };
        Ok(Index { root: root.to_path_buf(), scanned: now, entries, folders, dirs })
    }

    /// The folder at `path`'s title: its `.pocket-dir.json` title in `lang`,
    /// or for an album, which is one work, in the language it is in; else
    /// its name.
    pub fn dir_title(&self, path: &str, lang: &str) -> String {
        let dir = self.dirs.get(path);
        let lang = dir.filter(|d| d.kind == "album").and_then(|d| d.language.as_deref()).unwrap_or(lang);
        match dir.and_then(|d| d.title(lang)) {
            Some(title) => title.to_string(),
            None => path.rsplit('/').next().unwrap_or(path).to_string(),
        }
    }

    /// Where the folder at `path` goes among its siblings: by its `order`,
    /// then folders without one, by name.
    pub fn dir_order(&self, path: &str) -> i64 {
        self.dirs.get(path).and_then(|d| d.order).unwrap_or(i64::MAX)
    }

    /// The folders described directly inside `path` (`""` for the root),
    /// including those with nothing in them yet.
    pub fn described_children<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.dirs.keys().map(String::as_str).filter(move |k| match k.rsplit_once('/') {
            Some((parent, _)) => parent == path,
            None => path.is_empty(),
        })
    }

    /// The online albums' episodes not downloaded yet, at or under the
    /// folder `path` (`""` for all), with the path of the album of each.
    pub fn remote_episodes(&self, path: &str) -> Vec<(&str, &Episode)> {
        let here: HashSet<&str> = self.present().map(|e| e.path.as_str()).collect();
        let within = |k: &str| path.is_empty() || k == path || k.strip_prefix(path).is_some_and(|r| r.starts_with('/'));
        let mut out = Vec::new();
        let mut buf = String::new();
        for (k, d) in self.dirs.iter().filter(|(k, d)| d.kind == "album" && within(k)) {
            for e in &d.episodes {
                buf.clear();
                buf.push_str(k);
                buf.push('/');
                buf.push_str(&e.dir);
                if !here.contains(buf.as_str()) {
                    out.push((k.as_str(), e));
                }
            }
        }
        out
    }

    /// The items inside the folder at `path` (`""` for the root), at any depth.
    pub fn under<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.present().filter(move |e| path.is_empty() || e.path.strip_prefix(path).is_some_and(|r| r.starts_with('/')))
    }
}

fn entry_for(root: &Path, found: Found, known: &HashMap<(String, String), &FileRec>, now: i64) -> Option<Entry> {
    let dir = found.dir.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
    let mut files = Vec::new();
    for name in found.media() {
        let path = dir.join(&name);
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        let (size, mtime) = (meta.len(), mtime(&meta));
        let id = match known.get(&(found.dir.clone(), name.clone())) {
            Some(rec) if rec.size == size && rec.mtime == mtime => rec.id.clone(),
            _ => match file_id(&path) {
                Ok(id) => id,
                Err(_) => continue,
            },
        };
        files.push(FileRec { name, id, size, mtime });
    }
    let id = files.first()?.id.clone();
    Some(Entry {
        id,
        kind: found.kind(),
        title: found.title(),
        auto_turn: found.auto_turn(),
        transcript: found.transcript(),
        subtitles: found.subtitles,
        article: found.article,
        material_kind: found.material_kind,
        tags: found.tags,
        difficulty: found.difficulty,
        path: found.dir,
        meta: found.meta,
        pdf: found.pdf,
        pages: found.pages,
        tracks: found.tracks,
        videos: found.videos,
        cover: found.cover,
        shared_cover: None,
        files,
        missing: false,
        seen: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shelf-index-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn keeps_missing_items_and_brings_them_back() {
        let root = tmp("root");
        let save = tmp("save");
        put(&root, "Books/Big/book.pdf", b"pdf big");
        put(&root, "Books/Big/p001.mp3", b"audio 1");
        put(&root, "Songs/01 Hello.mp3", b"hello");
        let first = Index::default().scan(&root, Scan::Quick, 100).unwrap();
        assert_eq!(first.present().count(), 2);
        let big = first.entries.iter().find(|e| e.path == "Books/Big").unwrap().clone();
        assert_eq!(big.kind, Kind::Book);
        assert_eq!(big.id, file_id(&root.join("Books/Big/book.pdf")).unwrap());
        assert_eq!(big.file_id("p001.mp3"), Some(file_id(&root.join("Books/Big/p001.mp3")).unwrap().as_str()));
        assert!(big.auto_turn);

        first.store(&save).unwrap();
        let loaded = Index::load(&save);
        assert_eq!(loaded, first);

        std::fs::rename(root.join("Books/Big"), root.join("Big moved")).unwrap();
        std::fs::remove_dir_all(root.join("Songs")).unwrap();
        let second = loaded.scan(&root, Scan::Quick, 200).unwrap();
        let moved = second.by_id(&big.id).unwrap();
        assert_eq!((moved.path.as_str(), moved.missing), ("Big moved", false), "a moved book keeps its ID");
        let songs: Vec<&Entry> = second.entries.iter().filter(|e| e.kind == Kind::Album).collect();
        assert_eq!(songs.len(), 1);
        assert!(songs[0].missing);
        assert_eq!(songs[0].title, "Songs");
        assert_eq!(songs[0].seen, 100);

        put(&root, "Elsewhere/again.mp3", b"hello");
        let third = second.scan(&root, Scan::Quick, 300).unwrap();
        let back = third.by_id(&songs[0].id).unwrap();
        assert!(!back.missing, "the same file copied back returns");
        assert_eq!(third.entries.iter().filter(|e| e.id == songs[0].id).count(), 1);

        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(third.scan(&root, Scan::Quick, 400), Err(ScanError::Offline));
        std::fs::remove_dir_all(save).unwrap();
    }

    #[test]
    fn quick_scans_reuse_ids_and_full_scans_rehash() {
        let folders = tmp("folders");
        let save = tmp("folders-save");
        put(&folders, "Books/cover.png", b"art");
        put(&folders, "Books/A/One/1.mp3", b"one");
        put(&folders, "Books/A/Two/2.mp3", b"two");
        put(&folders, "Books B/3.mp3", b"three");
        let index = Index::default().scan(&folders, Scan::Quick, 1).unwrap();
        assert_eq!(index.folders.keys().collect::<Vec<_>>(), ["Books"]);
        assert_eq!(index.folders["Books"].file, "cover.png");
        assert_eq!(index.folders["Books"].size, 3);
        let inside: Vec<&str> = index.under("Books").map(|e| e.path.as_str()).collect();
        assert_eq!(inside, ["Books/A/One", "Books/A/Two"], "not Books B");
        assert_eq!(index.under("").count(), 3);
        index.store(&save).unwrap();
        assert_eq!(Index::load(&save), index);
        std::fs::remove_dir_all(folders).unwrap();
        std::fs::remove_dir_all(save).unwrap();

        let root = tmp("reuse");
        put(&root, "A/1.mp3", b"one");
        let first = Index::default().scan(&root, Scan::Quick, 1).unwrap();
        let mut stale = first.clone();
        stale.entries[0].files[0].id = "stale".into();
        stale.entries[0].id = "stale".into();
        let quick = stale.scan(&root, Scan::Quick, 2).unwrap();
        assert_eq!(quick.present().next().unwrap().id, "stale", "unchanged files are not read again");
        let full = stale.scan(&root, Scan::Full, 3).unwrap();
        assert_eq!(full.present().next().unwrap().id, first.entries[0].id);
        assert!(full.entries.iter().any(|e| e.id == "stale" && e.missing));

        let other = tmp("other");
        put(&other, "B/2.mp3", b"two");
        let switched = full.scan(&other, Scan::Quick, 4).unwrap();
        assert_eq!(switched.entries.len(), 1, "another root starts a fresh index");
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn quick_scan_detects_replacement_in_the_same_second() {
        let root = tmp("replace");
        let replace = |bytes: &[u8], millis| {
            put(&root, "Book/book.pdf", bytes);
            let file = std::fs::File::options().write(true).open(root.join("Book/book.pdf")).unwrap();
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(millis)).unwrap();
        };
        replace(b"old", 1_700_000_000_100);
        let first = Index::default().scan(&root, Scan::Quick, 1).unwrap();
        replace(b"new", 1_700_000_000_800);
        let second = first.scan(&root, Scan::Quick, 2).unwrap();
        assert_ne!(first.present().next().unwrap().id, second.present().next().unwrap().id);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn quick_scan_without_dir_refresh_reuses_dirs_and_finds_new_episodes() {
        let root = tmp("reuse-dirs");
        let save = tmp("reuse-dirs-save");
        put(
            &root,
            "Album/.pocket-dir.json",
            br#"{"kind":"album","episodes":[{"dir":"001","title":"One","files":[]},{"dir":"002","title":"Two","files":[]}]}"#,
        );
        put(&root, "Album/001/a.mp3", b"one");
        let first = Index::default().scan(&root, Scan::Quick, 1).unwrap();
        assert_eq!(first.remote_episodes("").len(), 1);
        assert_eq!(first.remote_episodes("")[0].1.dir, "002");

        // Newly unpacked episode appears without re-reading `.pocket-dir.json`.
        put(&root, "Album/002/b.mp3", b"two");
        let incremental = first.scan_with_dirs(&root, Scan::Quick, 2, false).unwrap();
        assert!(Arc::ptr_eq(&first.dirs, &incremental.dirs), "reuses shared dirs Arc");
        assert_eq!(incremental.present().count(), 2);
        assert!(incremental.remote_episodes("").is_empty());

        incremental.store(&save).unwrap();
        assert_eq!(Index::load(&save), incremental);
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(save).unwrap();
    }
}
