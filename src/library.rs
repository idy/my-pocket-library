//! The library folder's format. Each folder that holds media files directly
//! is one item; folders above items only group them, and the app shows that
//! tree as it is.
//!
//! - A **book** has pages: one PDF, or images named by number (`001.jpg`).
//! - An **album** has audio files only.
//! - A **video set** has video files (and no pages).
//!
//! Audio files named `pNNN…` belong to page NNN, counted as the PDF's or the
//! images' own page order, not the number printed on the page. `pNNN-K`
//! is page NNN's K-th part. Text after a space is its title. Other audio
//! files are plain tracks. `cover.jpg` or `cover.png` is the cover, and the
//! optional `book.json` sets `title`, `series`, `level`, `kind` (`picture`
//! or `textbook`) and `auto_turn`.
//!
//! An item's text is `subtitles.srt`, timed against its audio played in
//! order as one recording, or `article.txt`; either may start with a dot.
//! A book or album with subtitles reads as captions instead of pages, and
//! so does one with only an article when `.material.json` names a `kind`
//! other than `picture-book` or `textbook`: transcripts of talks and long
//! stories are printed from their PDF, not read from the screen.

use crate::natural;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const AUDIO: &[&str] = &["mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav"];
pub const VIDEO: &[&str] = &["mp4", "m4v", "mkv", "webm", "mov"];
pub const IMAGE: &[&str] = &["jpg", "jpeg", "png"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Book,
    Album,
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    Pdf,
    Image,
    Audio,
    Video,
}

fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

pub fn file_type(name: &str) -> Option<FileType> {
    let ext = extension(name)?;
    if ext == "pdf" {
        Some(FileType::Pdf)
    } else if IMAGE.contains(&ext.as_str()) {
        Some(FileType::Image)
    } else if AUDIO.contains(&ext.as_str()) {
        Some(FileType::Audio)
    } else if VIDEO.contains(&ext.as_str()) {
        Some(FileType::Video)
    } else {
        None
    }
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// An audio file's place: the page it belongs to, its part on that page and
/// its title.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<u32>,
    pub title: String,
}

/// Reads `p012`, `p012-2`, `p012 Title` and `p012-2 Title` (any case);
/// anything else is a plain track titled by its name without a leading
/// number such as `01 `.
pub fn parse_track(file: &str) -> Track {
    let name = stem(file);
    let plain = || {
        let title = name.trim_start_matches(|c: char| c.is_ascii_digit());
        let title = title.trim_start_matches([' ', '-', '_', '.']);
        Track { file: file.into(), page: None, part: None, title: if title.is_empty() { name } else { title }.into() }
    };
    let Some(rest) = name.strip_prefix(['p', 'P']) else { return plain() };
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || digits > 4 {
        return plain();
    }
    let page: u32 = rest[..digits].parse().unwrap_or(0);
    let mut rest = &rest[digits..];
    let mut part = None;
    if let Some(after) = rest.strip_prefix('-') {
        let n = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if n > 0 && (after.len() == n || after[n..].starts_with([' ', '_'])) {
            part = after[..n].parse().ok();
            rest = &after[n..];
        }
    }
    if page == 0 || !(rest.is_empty() || rest.starts_with([' ', '_'])) {
        return plain();
    }
    let title = rest.trim_start_matches([' ', '_']).trim().to_string();
    Track { file: file.into(), page: Some(page), part, title }
}

/// What `book.json` may say about an item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_turn: Option<bool>,
}

/// One item's files, found in its folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// The folder, relative to the library root, with `/` between names.
    pub dir: String,
    pub pdf: Option<String>,
    pub pages: Vec<String>,
    pub tracks: Vec<Track>,
    pub videos: Vec<String>,
    pub cover: Option<String>,
    pub meta: Meta,
    /// The subtitles and the article, by file name.
    pub subtitles: Option<String>,
    pub article: Option<String>,
    /// The `kind` of `.material.json`, such as `picture-book` or `podcast`.
    pub material_kind: Option<String>,
    /// Its `tags` and `difficulty.level`, shown on the shelf and searched.
    pub tags: Vec<String>,
    pub difficulty: Option<String>,
    /// Problems the checker reports: unreadable `book.json`, extra PDFs,
    /// audio for pages the book lacks.
    pub warnings: Vec<String>,
}

impl Found {
    pub fn kind(&self) -> Kind {
        if self.pdf.is_some() || !self.pages.is_empty() {
            Kind::Book
        } else if !self.videos.is_empty() {
            Kind::Video
        } else {
            Kind::Album
        }
    }

    /// The item's title: `book.json`'s, else the folder's name.
    pub fn title(&self) -> String {
        self.meta.title.clone().unwrap_or_else(|| self.dir.rsplit('/').next().unwrap_or("").to_string())
    }

    /// Whether the item reads as its text rather than its pages.
    pub fn transcript(&self) -> bool {
        if self.kind() == Kind::Video {
            return false;
        }
        let prose = self.material_kind.as_deref().is_some_and(|k| !matches!(k, "picture-book" | "textbook"));
        self.subtitles.is_some() || (self.article.is_some() && prose)
    }

    /// Every media file, the main one first: the PDF or the first page, the
    /// first video, or the first track.
    pub fn media(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        out.extend(self.pdf.iter().cloned());
        out.extend(self.pages.iter().cloned());
        out.extend(self.videos.iter().cloned());
        out.extend(self.tracks.iter().map(|t| t.file.clone()));
        out
    }

    /// Whether finishing a page's audio turns to the next page: what
    /// `book.json` says, else true when the book has audio, every track
    /// belongs to a page and no page has more than one.
    pub fn auto_turn(&self) -> bool {
        if self.kind() != Kind::Book || self.tracks.is_empty() {
            return false;
        }
        if let Some(set) = self.meta.auto_turn {
            return set;
        }
        match self.meta.kind.as_deref() {
            Some("textbook") => return false,
            Some("picture") => return self.tracks.iter().any(|t| t.page.is_some()),
            _ => {}
        }
        let mut pages: Vec<u32> = Vec::new();
        for t in &self.tracks {
            match t.page {
                Some(p) if !pages.contains(&p) => pages.push(p),
                _ => return false,
            }
        }
        true
    }
}

/// Whether a folder entry is listed at all.
pub fn visible(name: &str) -> bool {
    !name.starts_with('.') && name != "System Volume Information" && name != "lost+found" && name != "$RECYCLE.BIN"
}

fn is_page_image(name: &str) -> bool {
    let s = stem(name);
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn is_cover(name: &str) -> bool {
    stem(name).eq_ignore_ascii_case("cover")
}

/// The file in `names` called `want`, with or without a leading dot.
fn text_file(names: &[String], want: &str) -> Option<String> {
    let mut found: Vec<&String> =
        names.iter().filter(|n| n.strip_prefix('.').unwrap_or(n).eq_ignore_ascii_case(want)).collect();
    found.sort_by_key(|n| n.starts_with('.'));
    found.first().map(|n| n.to_string())
}

/// What the shelf shows of `.material.json`: its `kind`, `tags` and
/// `difficulty.level`. Anything that does not read is left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Material {
    pub kind: Option<String>,
    pub tags: Vec<String>,
    pub level: Option<String>,
}

pub fn material(text: &str) -> Material {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return Material::default() };
    let string = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_str()).map(str::to_string);
    let tags = value.get("tags").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|t| t.as_str()).map(str::to_string).collect());
    Material {
        kind: string(value.get("kind")),
        tags: tags.unwrap_or_default(),
        level: string(value.get("difficulty").and_then(|d| d.get("level"))),
    }
}

/// What the files of one folder make, or nothing for a folder without media.
/// `files` are the names of the folder's files, hidden ones included;
/// `book_json` its `book.json`.
pub fn read_item(dir: &str, files: &[String], book_json: Option<&str>) -> Option<Found> {
    let mut names: Vec<String> = files.iter().filter(|n| visible(n)).cloned().collect();
    natural::sort(&mut names);
    let mut found = Found { dir: dir.into(), ..Found::default() };
    let mut pdfs = Vec::new();
    for name in &names {
        match file_type(name) {
            Some(FileType::Pdf) => pdfs.push(name.clone()),
            Some(FileType::Image) if is_cover(name) => {
                if found.cover.is_none() {
                    found.cover = Some(name.clone());
                }
            }
            Some(FileType::Image) if is_page_image(name) => found.pages.push(name.clone()),
            Some(FileType::Audio) => found.tracks.push(parse_track(name)),
            Some(FileType::Video) => found.videos.push(name.clone()),
            _ => {}
        }
    }
    if pdfs.is_empty() && found.pages.is_empty() && found.tracks.is_empty() && found.videos.is_empty() {
        return None;
    }
    found.subtitles = text_file(files, "subtitles.srt");
    found.article = text_file(files, "article.txt");
    if let Some(first) = pdfs.first() {
        found.pdf = Some(first.clone());
        if pdfs.len() > 1 {
            found.warnings.push(format!("more than one PDF; only {first} is used"));
        }
        if !found.pages.is_empty() {
            found.warnings.push("both a PDF and page images; the images are ignored".into());
            found.pages.clear();
        }
    }
    if found.kind() == Kind::Album && found.tracks.iter().any(|t| t.page.is_some()) {
        found.warnings.push("audio names pages, but the folder has no PDF or page images".into());
    }
    if found.kind() == Kind::Book && !found.videos.is_empty() {
        found.warnings.push("videos in a book folder are ignored".into());
        found.videos.clear();
    }
    if let Some(text) = book_json {
        match serde_json::from_str::<Meta>(text) {
            Ok(meta) => found.meta = meta,
            Err(e) => found.warnings.push(format!("book.json: {e}")),
        }
    }
    found.tracks.sort_by(|a, b| {
        let key = |t: &Track| (t.page.is_none(), t.page.unwrap_or(0), t.part.unwrap_or(0));
        key(a).cmp(&key(b)).then_with(|| natural::compare(&a.file, &b.file))
    });
    Some(found)
}

/// Checks audio pages against a book's page count, once it is known.
pub fn page_warnings(found: &Found, pages: u32) -> Vec<String> {
    found
        .tracks
        .iter()
        .filter_map(|t| {
            t.page.filter(|&p| p > pages).map(|p| format!("{} is for page {p}, but the book has {pages}", t.file))
        })
        .collect()
}

/// Every item under `root`, in the tree's natural order. Hidden folders are
/// skipped; an item's own subfolders are not searched.
pub fn walk(root: &Path) -> Vec<Found> {
    walk_all(root).0
}

/// Every item under `root`, and the covers of the folders above items:
/// `cover.jpg` or `cover.png` in a folder that is not itself an item, by the
/// folder's path relative to the root.
pub fn walk_all(root: &Path) -> (Vec<Found>, BTreeMap<String, String>) {
    let mut out = Vec::new();
    let mut covers = BTreeMap::new();
    walk_into(root, "", &mut out, &mut covers, 0);
    (out, covers)
}

fn walk_into(dir: &Path, rel: &str, out: &mut Vec<Found>, covers: &mut BTreeMap<String, String>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains(['\n', '\r']) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() && visible(&name) {
            folders.push(name);
        } else if path.is_file() {
            files.push(name);
        }
    }
    let book_json =
        files.iter().any(|n| n == "book.json").then(|| std::fs::read_to_string(dir.join("book.json")).ok()).flatten();
    if !rel.is_empty() {
        if let Some(mut found) = read_item(rel, &files, book_json.as_deref()) {
            if files.iter().any(|n| n == ".material.json") {
                let m = std::fs::read_to_string(dir.join(".material.json")).map(|t| material(&t)).unwrap_or_default();
                found.material_kind = m.kind;
                found.tags = m.tags;
                found.difficulty = m.level;
            }
            out.push(found);
            return;
        }
        natural::sort(&mut files);
        if let Some(cover) = files.iter().find(|n| file_type(n) == Some(FileType::Image) && is_cover(n)) {
            covers.insert(rel.to_string(), cover.clone());
        }
    }
    if depth >= 12 {
        return;
    }
    natural::sort(&mut folders);
    for name in folders {
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        walk_into(&dir.join(&name), &child, out, covers, depth + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_page_numbers_parts_and_titles() {
        let t = parse_track("p012-2 Let's chant.mp3");
        assert_eq!((t.page, t.part, t.title.as_str()), (Some(12), Some(2), "Let's chant"));
        let t = parse_track("P001.m4a");
        assert_eq!((t.page, t.part, t.title.as_str()), (Some(1), None, ""));
        let t = parse_track("p3_Hello.ogg");
        assert_eq!((t.page, t.part, t.title.as_str()), (Some(3), None, "Hello"));
        let t = parse_track("p007-1.mp3");
        assert_eq!((t.page, t.part, t.title.as_str()), (Some(7), Some(1), ""));
        for plain in ["piano.mp3", "p0.mp3", "p12abc.mp3", "pop 01.mp3", "p12345.mp3"] {
            assert_eq!(parse_track(plain).page, None, "{plain}");
        }
        assert_eq!(parse_track("01 Hello Song.mp3").title, "Hello Song");
        assert_eq!(parse_track("07.mp3").title, "07");
    }

    #[test]
    fn sorts_an_items_files_into_kinds() {
        let book = read_item(
            "RAZ/A/Big",
            &names(&["p002.mp3", "book.pdf", "p001.mp3", "cover.JPG", "notes.txt", ".DS_Store"]),
            None,
        )
        .unwrap();
        assert_eq!(book.kind(), Kind::Book);
        assert_eq!(book.pdf.as_deref(), Some("book.pdf"));
        assert_eq!(book.cover.as_deref(), Some("cover.JPG"));
        assert_eq!(book.tracks.iter().map(|t| t.page).collect::<Vec<_>>(), [Some(1), Some(2)]);
        assert_eq!(book.title(), "Big");
        assert_eq!(book.media(), ["book.pdf", "p001.mp3", "p002.mp3"]);
        assert!(book.auto_turn());

        let images = read_item("x", &names(&["10.jpg", "2.jpg", "1.png", "cover.png"]), None).unwrap();
        assert_eq!(images.pages, ["1.png", "2.jpg", "10.jpg"]);
        assert_eq!(images.kind(), Kind::Book);
        assert!(!images.auto_turn(), "no audio");

        let album = read_item("Songs", &names(&["10 b.mp3", "2 a.flac", "cover.jpg"]), None).unwrap();
        assert_eq!(album.kind(), Kind::Album);
        assert_eq!(album.tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["a", "b"]);

        let video = read_item("Peppa", &names(&["S01E02.mp4", "S01E01.mkv", "theme.mp3"]), None).unwrap();
        assert_eq!(video.kind(), Kind::Video);
        assert_eq!(video.videos, ["S01E01.mkv", "S01E02.mp4"]);

        assert_eq!(read_item("empty", &names(&["readme.txt", "cover.jpg"]), None), None);
    }

    #[test]
    fn transcripts_read_as_text() {
        let talk = read_item("Talk", &names(&["book.pdf", "p001.mp3", ".subtitles.srt", ".DS_Store"]), None).unwrap();
        assert_eq!(talk.subtitles.as_deref(), Some(".subtitles.srt"));
        assert_eq!(talk.tracks.len(), 1, "hidden files are not media");
        assert!(talk.transcript());
        let mut story = read_item("Story", &names(&["book.pdf", "01 Reading.mp3", ".article.txt"]), None).unwrap();
        assert!(!story.transcript(), "an article alone keeps the pages");
        let m = material(r#"{"version":1,"kind":"story","tags":["family",3],"difficulty":{"level":"A"}}"#);
        assert_eq!((m.tags.clone(), m.level.as_deref()), (vec!["family".to_string()], Some("A")));
        assert_eq!(material("not json"), Material::default());
        story.material_kind = m.kind;
        assert!(story.transcript());
        story.material_kind = Some("picture-book".into());
        assert!(!story.transcript());
        let clip = read_item("Clip", &names(&["a.mp4", "subtitles.srt"]), None).unwrap();
        assert!(!clip.transcript(), "videos keep playing as videos");
    }

    #[test]
    fn textbooks_do_not_turn_pages_by_themselves() {
        let parts = read_item("PEP", &names(&["book.pdf", "p012-1 Talk.mp3", "p012-2 Chant.mp3"]), None).unwrap();
        assert_eq!(parts.tracks.iter().map(|t| t.part).collect::<Vec<_>>(), [Some(1), Some(2)]);
        assert!(!parts.auto_turn(), "two parts on one page");
        let loose = read_item("PEP", &names(&["book.pdf", "p001.mp3", "Track 05.mp3"]), None).unwrap();
        assert_eq!(loose.tracks.iter().map(|t| t.file.as_str()).collect::<Vec<_>>(), ["p001.mp3", "Track 05.mp3"]);
        assert!(!loose.auto_turn(), "a track without a page");

        let json = r#"{"title":"Unit 1","kind":"textbook"}"#;
        let set = read_item("Book", &names(&["book.pdf", "p001.mp3", "p002.mp3"]), Some(json)).unwrap();
        assert_eq!(set.title(), "Unit 1");
        assert!(!set.auto_turn());
        let forced =
            read_item("Book", &names(&["book.pdf", "p012-1 a.mp3", "p012-2 b.mp3"]), Some(r#"{"auto_turn":true}"#))
                .unwrap();
        assert!(forced.auto_turn());
        let broken = read_item("Book", &names(&["book.pdf"]), Some("{nope")).unwrap();
        assert_eq!(broken.warnings.len(), 1);
    }

    #[test]
    fn warns_about_what_it_ignores() {
        let two = read_item("x", &names(&["b.pdf", "a.pdf", "1.jpg", "clip.mp4"]), None).unwrap();
        assert_eq!(two.pdf.as_deref(), Some("a.pdf"));
        assert!(two.pages.is_empty() && two.videos.is_empty());
        assert_eq!(two.warnings.len(), 3);
        let pageless = read_item("x", &names(&["p001.mp3"]), None).unwrap();
        assert_eq!(pageless.kind(), Kind::Album);
        assert_eq!(pageless.warnings.len(), 1);
        let book = read_item("x", &names(&["book.pdf", "p001.mp3", "p009.mp3"]), None).unwrap();
        assert_eq!(page_warnings(&book, 8), ["p009.mp3 is for page 9, but the book has 8"]);
    }

    #[test]
    fn walks_the_tree_to_its_items() {
        let root = std::env::temp_dir().join(format!("shelf-walk-{}", std::process::id()));
        for (dir, file) in [
            ("绘本/RAZ/Level A/Big and Small", "book.pdf"),
            ("绘本/RAZ/Level A/Big and Small/extra", "p001.mp3"),
            ("绘本/RAZ/Level B/Cats", "001.jpg"),
            ("儿歌/Super Simple", "01 Hello.mp3"),
            ("视频/Peppa", "S01E01.mp4"),
            (".hidden/x", "a.mp3"),
            ("empty/folder", "readme.txt"),
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join(file), b"x").unwrap();
        }
        std::fs::write(root.join("loose.mp3"), b"x").unwrap();
        std::fs::write(root.join("绘本/cover.JPG"), b"x").unwrap();
        std::fs::write(root.join("绘本/RAZ/Level A/Big and Small/cover.jpg"), b"x").unwrap();
        std::fs::write(root.join("cover.png"), b"x").unwrap();
        let items = walk(&root);
        let dirs: Vec<&str> = items.iter().map(|f| f.dir.as_str()).collect();
        assert_eq!(
            dirs,
            ["儿歌/Super Simple", "绘本/RAZ/Level A/Big and Small", "绘本/RAZ/Level B/Cats", "视频/Peppa"]
        );
        let (_, covers) = walk_all(&root);
        assert_eq!(covers.into_iter().collect::<Vec<_>>(), [("绘本".to_string(), "cover.JPG".to_string())]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
