//! The library index, `library.jsonl` in the save folder: a header line with
//! the root, then one line per item. It can always be rebuilt from the
//! folder. A quick scan reuses a file's ID while its path, size and
//! modification time are unchanged; a full rebuild hashes every file again.
//!
//! Items whose files are gone from a present root stay in the index marked
//! `missing`, so their reading history keeps its title; the same file found
//! again, anywhere, brings its item back. When the root itself is absent (the
//! card is out), nothing is scanned and nothing is marked.

use crate::id::file_id;
use crate::library::{self, Found, Kind, Meta, Track};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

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
    pub auto_turn: bool,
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
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    pub root: PathBuf,
    pub scanned: i64,
    pub entries: Vec<Entry>,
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
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Index {
    pub fn load(save: &Path) -> Index {
        let Ok(text) = std::fs::read_to_string(save.join(FILE)) else { return Index::default() };
        let mut lines = text.lines();
        let Some(header) = lines.next().and_then(|l| serde_json::from_str::<Header>(l).ok()) else {
            return Index::default();
        };
        let entries = lines.filter_map(|l| serde_json::from_str::<Entry>(l).ok()).collect();
        Index { root: header.root.into(), scanned: header.scanned, entries }
    }

    pub fn store(&self, save: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(save)?;
        let tmp = save.join(format!("{FILE}.new"));
        {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            let header = Header { shelf: 1, root: self.root.to_string_lossy().into_owned(), scanned: self.scanned };
            writeln!(out, "{}", serde_json::to_string(&header)?)?;
            for entry in &self.entries {
                writeln!(out, "{}", serde_json::to_string(entry)?)?;
            }
            out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        }
        std::fs::rename(tmp, save.join(FILE))
    }

    pub fn present(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| !e.missing)
    }

    pub fn by_id(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id && !e.missing).or_else(|| self.entries.iter().find(|e| e.id == id))
    }

    /// Scans `root`, reusing what this index knows of it.
    pub fn scan(&self, root: &Path, mode: Scan, now: i64) -> Result<Index, ScanError> {
        if !root.is_dir() {
            return Err(ScanError::Offline);
        }
        let same_root = self.root == root;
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
        for found in library::walk(root) {
            if let Some(entry) = entry_for(root, found, &known, now) {
                entries.push(entry);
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
        Ok(Index { root: root.to_path_buf(), scanned: now, entries })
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
        path: found.dir,
        meta: found.meta,
        pdf: found.pdf,
        pages: found.pages,
        tracks: found.tracks,
        videos: found.videos,
        cover: found.cover,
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
}
