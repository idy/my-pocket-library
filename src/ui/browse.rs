//! The shelf, browsed by the library's own folders as a row of tall cards
//! that turns like a carousel: the card in front is large, the ones beside
//! it smaller and turned toward it, and its name, kind, level and progress
//! are written below it. Left and Right turn one card and L and R ten; a
//! row of four or more goes round without end. Folders come first; a
//! folder's card shows its own `cover.jpg` or `cover.png`, else its first
//! books' covers inside a tinted frame, and its name is its `.pocket-dir.json`
//! title. X searches the whole library, by title, folder, tag and level, on an
//! on-screen keyboard (and direct desktop typing).
//!
//! Card faces are cached as off-screen targets keyed by cell key and visual
//! state hash so steady frames perform zero FBO repaints.
//!
//! The home screen is the library's top row, with the book last read in
//! front of it and the settings after it.
//!
//! An online album shows its episodes in the catalogue's order, those not
//! downloaded yet dimmed with a cloud, and before them a card that
//! downloads them all. A downloads an episode or the album in the
//! background; their progress shows on their cards.
//!
//! A folder whose items have no covers of their own, such as the chapters
//! of a book, is a list instead: the folder's cover on the left and its
//! items on the right, chosen with Up and Down, L and R a page at a time.

use super::app::{open_entry, Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::covers::{Look, BOOK_RADIUS, CARD_H, CARD_RADIUS, CARD_W};
use super::gfx::Target;
use super::input::Button;
use super::options::Options;
use super::recent::Recent;
use super::text::Face;
use super::widgets::{self, List};
use shelf::anim::{ease_out_back, ease_out_cubic, lerp, Spring};
use shelf::art::Icon;
use shelf::i18n::{code, size, t};
use shelf::index::Entry;
use shelf::library::{DirExt, Episode, Kind};
use shelf::online::Task;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Room around a card's picture for its focus ring.
const PAD: f32 = 8.0;
/// A card `0`..`4` places from the front: horizontal offset, scale, turn in
/// degrees, and opacity. Extra slots fill wide desktop windows smoothly.
const PLACES: [(f32, f32, f32, f32); 5] = [
    (0.0, 1.0, 0.0, 1.0),
    (196.0, 0.74, 24.0, 0.62),
    (318.0, 0.56, 34.0, 0.28),
    (418.0, 0.48, 38.0, 0.14),
    (500.0, 0.44, 42.0, 0.0),
];
/// A row this long or longer goes round.
const WRAP: usize = 4;
const JUMP: i64 = 10;
const FACE_CACHE_MAX: usize = 12;
/// The on-screen keyboard, with the three word keys last.
const KEYS: [&[&str]; 4] = [
    &["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"],
    &["K", "L", "M", "N", "O", "P", "Q", "R", "S", "T"],
    &["U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3"],
    &["4", "5", "6", "7", "8", "9", "space", "delete", "done"],
];
const QUERY_MAX: usize = 24;
/// The list of a folder whose items share its cover.
const LIST_ROW: f32 = 64.0;
const LIST_TOP: f32 = 70.0;

enum Cell {
    /// A folder: its name on disk, its title, its path, how many items it
    /// holds and its first few, what it says of itself, how many online
    /// episodes under it are not downloaded, and whether it is an album.
    Folder {
        name: String,
        title: String,
        path: String,
        count: usize,
        books: Vec<Entry>,
        about: Option<String>,
        missing: usize,
        album: bool,
    },
    Item(Entry),
    /// An episode of the online album at `album` not downloaded yet.
    Remote {
        album: String,
        episode: Episode,
    },
    /// Downloads every episode of the album at `album` not there yet: how
    /// many those are, of how many, and their size.
    Pack {
        album: String,
        missing: usize,
        total: usize,
        bytes: u64,
    },
    /// The book last read, on the home row.
    Continue(Option<Entry>),
    Settings,
}

impl Cell {
    /// What stays the same for a card when the library changes under it.
    fn key(&self) -> String {
        match self {
            Cell::Folder { path, .. } => path.clone(),
            Cell::Item(e) => e.path.clone(),
            Cell::Remote { album, episode } => format!("{album}/{}", episode.dir),
            Cell::Pack { album, .. } => format!("{album}/\u{0}pack"),
            Cell::Continue(_) => "\u{0}continue".into(),
            Cell::Settings => "\u{0}settings".into(),
        }
    }
}

/// Where a card's book was drawn in its box, and its corner radius: what
/// the focus ring and the shadow follow.
type Outline = Option<(f32, f32, f32, f32, f32)>;

struct CachedFace {
    target: Target,
    sig: u64,
    outline: Outline,
    used: u64,
}

/// The search being typed: the words, the key in focus, and what they find.
struct Keys {
    query: String,
    row: usize,
    col: usize,
    found: usize,
    hits: Vec<String>,
}

pub struct Browse {
    path: Vec<String>,
    /// Whether this is the home row, the library's top.
    home: bool,
    /// The words searched for, when this shows a search.
    query: Option<String>,
    cells: Vec<Cell>,
    generation: Option<u64>,
    /// The card in front, counted on past the end in a row that goes round.
    focus: i64,
    /// Where the row has turned to, in cards.
    pos: Spring,
    /// An extra turn of the card in front, which wobbles back after a move.
    swing: Spring,
    /// Seconds since the card in front changed, to fade its name in.
    since: f32,
    age: f32,
    keys: Option<Keys>,
    /// The cards drawn this frame, far ones first: each cell index, key, and distance.
    shown: Vec<(usize, String, f32)>,
    /// Cached off-screen card faces keyed by cell key, so idle/side cards
    /// never repaint.
    face_cache: HashMap<String, CachedFace>,
    cache_tick: u64,
    /// The list, when the items share the folder's cover.
    list: Option<List>,
}

/// Where a card `d` places from the front is drawn: its offset from the
/// middle, scale, turn in degrees and opacity.
fn place(d: f32, wide: bool) -> (f32, f32, f32, f32) {
    let max_slot = if wide { 4.0 } else { 3.0 };
    let a = d.abs().min(max_slot);
    let max_i = if wide { 3 } else { 2 };
    let i = (a.floor() as usize).min(max_i);
    let f = a - i as f32;
    let (p, q) = (PLACES[i], PLACES[i + 1]);
    // On 4:3 (wide == false) fade out cleanly to 0 at slot 3 as before.
    let q_alpha = if !wide && i == 2 { 0.0 } else { q.3 };
    let side = if d < 0.0 { -1.0 } else { 1.0 };
    (lerp(p.0, q.0, f) * side, lerp(p.1, q.1, f), -lerp(p.2, q.2, f) * side, lerp(p.3, q_alpha, f))
}

/// A title's leading date, as in `2015-01-01 Time capsules`, and the rest.
fn split_date(title: &str) -> (Option<&str>, &str) {
    let b = title.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b.len() > 11 && digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10) && b[10] == b' ' {
        (Some(&title[..10]), title[11..].trim_start())
    } else {
        (None, title)
    }
}

/// What kind of thing an item is, in words.
fn kind_label(e: &Entry) -> &'static str {
    match e.material_kind.as_deref() {
        Some("picture-book") => t("k_picture"),
        Some("story") => t("k_story"),
        Some("podcast") => t("k_podcast"),
        Some("song") => t("k_song"),
        Some("textbook") => t("k_textbook"),
        _ => match e.kind {
            Kind::Book => t("book"),
            Kind::Album => t("album"),
            Kind::Video => t("video"),
        },
    }
}

/// The items whose title, folder, tags or level hold every word of `query`.
fn matches(ctx: &Ctx, query: &str) -> Vec<Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let lang = code();
    let mut found: Vec<Entry> = ctx
        .index
        .present()
        .filter(|e| {
            let level = e.difficulty.as_deref().or(e.meta.level.as_deref()).unwrap_or("");
            let mut folders = String::new();
            let mut at = e.path.as_str();
            while let Some((parent, _)) = at.rsplit_once('/') {
                folders.push_str(&ctx.index.dir_title(parent, lang));
                folders.push(' ');
                at = parent;
            }
            let hay = format!("{} {} {folders} {} {level}", e.title, e.path, e.tags.join(" ")).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .cloned()
        .collect();
    found.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
    found
}

fn list_rows_for(h: f32) -> usize {
    (((h - LIST_TOP - 54.0) / LIST_ROW).floor() as usize).max(4)
}

fn hash_dl(state: Option<Option<f32>>, time: f64, hasher: &mut impl Hasher) {
    match state {
        None => 0u8.hash(hasher),
        Some(Some(f)) => {
            1u8.hash(hasher);
            ((f * 100.0).round() as i32).hash(hasher);
        }
        Some(None) => {
            // Animate waiting spinner at ~20 Hz to keep FBO repaints modest.
            2u8.hash(hasher);
            ((time * 20.0).floor() as i64).hash(hasher);
        }
    }
}

impl Browse {
    pub fn new(ctx: &Ctx, path: Vec<String>) -> Browse {
        let mut b = Self::blank(path, None, false);
        b.refresh(ctx);
        b
    }

    /// The home row, read once the app is running.
    pub fn home() -> Browse {
        Self::blank(Vec::new(), None, true)
    }

    fn search(ctx: &Ctx, query: String) -> Browse {
        let mut b = Self::blank(Vec::new(), Some(query), false);
        b.refresh(ctx);
        b
    }

    fn blank(path: Vec<String>, query: Option<String>, home: bool) -> Browse {
        Browse {
            path,
            home,
            query,
            cells: Vec::new(),
            generation: None,
            focus: 0,
            pos: Spring::new(0.0),
            swing: Spring::wobbly(0.0),
            since: 0.0,
            age: 0.0,
            keys: None,
            shown: Vec::new(),
            face_cache: HashMap::new(),
            cache_tick: 0,
            list: None,
        }
    }

    fn wraps(&self) -> bool {
        !self.home && self.list.is_none() && self.cells.len() >= WRAP
    }

    /// The cell in front.
    fn front(&self) -> usize {
        self.front_of(self.cells.len())
    }

    /// The cell in front of a row of `n`.
    fn front_of(&self, n: usize) -> usize {
        self.focus.rem_euclid(n.max(1) as i64) as usize
    }

    /// Reads the folder, or searches, again after the library changed.
    fn refresh(&mut self, ctx: &Ctx) {
        if self.generation == Some(ctx.index_generation) {
            return;
        }
        let first = self.generation.is_none();
        self.generation = Some(ctx.index_generation);
        let was = (!first && !self.cells.is_empty()).then(|| (self.front(), self.cells[self.front()].key()));
        self.cells = match &self.query {
            Some(query) => matches(ctx, query).into_iter().map(Cell::Item).collect(),
            None => self.read_folder(ctx),
        };
        let flat = self.query.is_none() && !self.home && !self.cells.is_empty() && self.cells.iter().all(shares_cover);
        let rows = list_rows_for(Canvas::now().h());
        match (flat, &mut self.list) {
            (true, None) => self.list = Some(List::new(rows)),
            (true, Some(l)) => l.set_rows(rows),
            (false, _) => self.list = None,
        }
        // Keep the same card in front when cards came or went before it.
        if let Some((old, key)) = was {
            if let Some(new) = self.cells.iter().position(|c| c.key() == key) {
                let delta = new as i64 - old as i64;
                self.focus += delta;
                self.pos.value += delta as f32;
            }
        }
        let n = self.cells.len() as i64;
        if n > 0 && !self.wraps() {
            self.focus = self.focus.rem_euclid(n);
        }
        if first || !self.wraps() {
            self.pos.snap(self.focus as f32);
        }
        let n = self.cells.len();
        if let Some(list) = &mut self.list {
            if first {
                list.jump(self.focus as usize, n);
            } else {
                list.focus = self.focus as usize;
            }
        }
    }

    fn read_folder(&self, ctx: &Ctx) -> Vec<Cell> {
        let depth = self.path.len();
        let here = self.path.join("/");
        let mut folders: Vec<(String, usize, Vec<Entry>)> = Vec::new();
        let mut items: Vec<Entry> = Vec::new();
        for e in ctx.index.present() {
            let parts: Vec<&str> = e.path.split('/').collect();
            if parts.len() <= depth || parts[..depth] != self.path[..] {
                continue;
            }
            if parts.len() == depth + 1 {
                items.push(e.clone());
                continue;
            }
            let name = parts[depth];
            let i = match folders.iter().position(|(n, _, _)| n == name) {
                Some(i) => i,
                None => {
                    folders.push((name.to_string(), 0, Vec::new()));
                    folders.len() - 1
                }
            };
            folders[i].1 += 1;
            folders[i].2.push(e.clone());
        }
        for path in ctx.index.described_children(&here) {
            let name = path.rsplit('/').next().unwrap_or(path);
            if !folders.iter().any(|(n, _, _)| n == name) {
                folders.push((name.to_string(), 0, Vec::new()));
            }
        }
        let full = |name: &str| if here.is_empty() { name.to_string() } else { format!("{here}/{name}") };
        folders.sort_by(|a, b| {
            let (pa, pb) = (full(&a.0), full(&b.0));
            ctx.index.dir_order(&pa).cmp(&ctx.index.dir_order(&pb)).then_with(|| shelf::natural::compare(&a.0, &b.0))
        });
        items.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
        let lang = code();
        let remote = ctx.index.remote_episodes(&here);
        let missing_in = |path: &str| {
            remote
                .iter()
                .filter(|(album, _)| *album == path || album.strip_prefix(path).is_some_and(|r| r.starts_with('/')))
                .count()
        };
        let mut cells: Vec<Cell> = Vec::new();
        if self.home {
            let last = ctx.progress.recent().into_iter().find_map(|r| ctx.index.by_id(&r.id).filter(|e| !e.missing));
            cells.push(Cell::Continue(last.cloned()));
        }
        cells.extend(folders.into_iter().map(|(name, count, mut books)| {
            books.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
            books.truncate(6);
            let path = full(&name);
            let title = ctx.index.dir_title(&path, lang);
            let dir = ctx.index.dirs.get(&path);
            let about = dir.and_then(|d| d.description(lang)).map(str::to_string);
            let album = dir.is_some_and(|d| d.kind == "album");
            let missing = missing_in(&path);
            Cell::Folder { name, title, path, count, books, about, missing, album }
        }));
        match ctx.index.dirs.get(&here).filter(|d| !d.episodes.is_empty()) {
            Some(album) => {
                // The catalogue's episodes, in its order, then anything else.
                let missing: Vec<&Episode> = remote.iter().filter(|(a, _)| *a == here).map(|(_, e)| *e).collect();
                if !missing.is_empty() {
                    let bytes = missing.iter().map(|e| e.size()).sum();
                    cells.push(Cell::Pack {
                        album: here.clone(),
                        missing: missing.len(),
                        total: album.episodes.len(),
                        bytes,
                    });
                }
                for episode in &album.episodes {
                    let path = full(&episode.dir);
                    match items.iter().position(|e| e.path == path) {
                        Some(i) => cells.push(Cell::Item(items.remove(i))),
                        None => cells.push(Cell::Remote { album: here.clone(), episode: episode.clone() }),
                    }
                }
                cells.extend(items.into_iter().map(Cell::Item));
            }
            None => cells.extend(items.into_iter().map(Cell::Item)),
        }
        if self.home {
            cells.push(Cell::Settings);
        }
        cells
    }

    /// The titles of the folders this one is in, and its own.
    fn crumbs(&self, ctx: &Ctx) -> Vec<String> {
        let lang = code();
        (1..=self.path.len()).map(|n| ctx.index.dir_title(&self.path[..n].join("/"), lang)).collect()
    }

    fn open(ctx: &mut Ctx, id: String, listen: bool) -> Nav {
        match open_entry(ctx, &id, listen) {
            Some(screen) => Nav::Push(screen),
            None => Nav::Stay,
        }
    }

    /// Turns the row `by` cards, or nudges it at either end of a short row.
    fn step(&mut self, by: i64) {
        let n = self.cells.len() as i64;
        if n == 0 || by == 0 {
            return;
        }
        let to = if self.wraps() { self.focus + by } else { (self.focus + by).clamp(0, n - 1) };
        let toward = by.signum() as f32;
        if to == self.focus {
            self.swing.velocity -= toward * 160.0;
            return;
        }
        self.swing.velocity -= toward * 220.0;
        self.focus = to;
        self.since = 0.0;
    }

    /// The cells near the front and how far from it each is, far ones first.
    fn visible(&self, wide: bool) -> Vec<(usize, String, f32)> {
        let n = self.cells.len();
        let p = self.pos.value;
        let max_d = if wide { 3.9 } else { 2.95 };
        let mut out: Vec<(usize, String, f32)> = (0..n)
            .map(|i| {
                let mut d = i as f32 - p;
                if self.wraps() {
                    let nf = n as f32;
                    d = d.rem_euclid(nf);
                    if d > nf / 2.0 {
                        d -= nf;
                    }
                }
                (i, self.cells[i].key(), d)
            })
            .filter(|(_, _, d)| d.abs() < max_d)
            .collect();
        out.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
        out
    }

    fn type_keys(&mut self, ctx: &mut Ctx) -> Nav {
        let i = &ctx.input;
        let (left, right, up, down) =
            (i.pressed(Button::Left), i.pressed(Button::Right), i.pressed(Button::Up), i.pressed(Button::Down));
        let (a, b, x) = (i.pressed(Button::A), i.pressed(Button::B), i.pressed(Button::X));
        let typed: Vec<char> = i.typed().to_vec();
        let typed_bs = i.typed_backspace();
        let typed_enter = i.typed_enter();
        let Some(k) = &mut self.keys else { return Nav::Stay };
        let width = |row: usize| KEYS[row].len() - 1;
        if left {
            k.col = k.col.saturating_sub(1);
        }
        if right {
            k.col = (k.col + 1).min(width(k.row));
        }
        if up {
            k.row = k.row.saturating_sub(1);
            k.col = k.col.min(width(k.row));
        }
        if down {
            k.row = (k.row + 1).min(KEYS.len() - 1);
            k.col = k.col.min(width(k.row));
        }
        let mut finish = x || typed_enter;
        let mut changed = false;
        for ch in typed {
            if k.query.chars().count() < QUERY_MAX {
                if ch == ' ' {
                    if !k.query.is_empty() && !k.query.ends_with(' ') {
                        k.query.push(' ');
                        changed = true;
                    }
                } else {
                    for c in ch.to_lowercase() {
                        k.query.push(c);
                    }
                    changed = true;
                }
            }
        }
        if a {
            match KEYS[k.row][k.col] {
                "space" => {
                    if !k.query.is_empty() && !k.query.ends_with(' ') {
                        k.query.push(' ');
                    }
                }
                "delete" => {
                    k.query.pop();
                }
                "done" => finish = true,
                key => {
                    if k.query.chars().count() < QUERY_MAX {
                        k.query.push_str(&key.to_ascii_lowercase());
                    }
                }
            }
            changed = true;
        }
        if b || typed_bs {
            if k.query.pop().is_none() {
                self.keys = None;
                return Nav::Stay;
            }
            changed = true;
        }
        if changed {
            let found = matches(ctx, &k.query);
            k.found = found.len();
            k.hits = found.iter().take(4).map(|e| split_date(&e.title).1.to_string()).collect();
        }
        if finish {
            let query = k.query.trim().to_string();
            let found = k.found;
            if query.is_empty() {
                self.keys = None;
            } else if found == 0 {
                ctx.toast(t("not_found"));
            } else {
                self.keys = None;
                return Nav::Push(Box::new(Browse::search(ctx, query)));
            }
        }
        Nav::Stay
    }

    /// Computes a stable visual signature for a card face so unchanged cards
    /// reuse their cached off-screen Target with zero FBO repaints.
    fn face_signature(ctx: &mut Ctx, cell: &Cell, w: u32, h: u32, ring_u8: u8) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        w.hash(&mut hasher);
        h.hash(&mut hasher);
        ring_u8.hash(&mut hasher);
        let root = ctx.root();
        let look_id = |look: Look| match look {
            Look::Waiting => 0u32,
            Look::Plain => 1u32,
            Look::Picture(tex) => tex.id + 2,
        };
        match cell {
            Cell::Continue(None) => {
                0u8.hash(&mut hasher);
                ctx.covers.tile(Icon::Recent, CARD_W, 0xffb25a, 0xe0663a).id.hash(&mut hasher);
            }
            Cell::Continue(Some(e)) => {
                1u8.hash(&mut hasher);
                return Self::face_signature(ctx, &Cell::Item(e.clone()), w, h, ring_u8);
            }
            Cell::Settings => {
                2u8.hash(&mut hasher);
                ctx.covers.tile(Icon::Settings, CARD_W, 0x8a93a6, 0x454b5a).id.hash(&mut hasher);
            }
            Cell::Remote { album, episode } => {
                3u8.hash(&mut hasher);
                let own = ctx.index.folder_cover(album).map(|(dir, f)| (dir.to_string(), f.clone()));
                let at = own.as_ref().map_or(album.as_str(), |(dir, _)| dir.as_str());
                let tint = widgets::tint(album);
                let look = ctx.covers.folder(at, own.as_ref().map(|(_, f)| f), &[], tint, &root, &ctx.renderer);
                look_id(look).hash(&mut hasher);
                episode.title.hash(&mut hasher);
                hash_dl(ctx.dl.wanted(album, &episode.dir), ctx.time, &mut hasher);
            }
            Cell::Pack { album, .. } => {
                4u8.hash(&mut hasher);
                let own = ctx.index.folder_cover(album).map(|(dir, f)| (dir.to_string(), f.clone()));
                let at = own.as_ref().map_or(album.as_str(), |(dir, _)| dir.as_str());
                let tint = widgets::tint(album);
                let look = ctx.covers.folder(at, own.as_ref().map(|(_, f)| f), &[], tint, &root, &ctx.renderer);
                look_id(look).hash(&mut hasher);
                hash_dl(ctx.dl.whole(album), ctx.time, &mut hasher);
            }
            Cell::Folder { title, path, books, missing, album, count, .. } => {
                5u8.hash(&mut hasher);
                let tint = widgets::tint(path);
                let own = ctx.index.folder_cover(path).map(|(dir, f)| (dir.to_string(), f.clone()));
                let books: Vec<&Entry> = books.iter().collect();
                let at = own.as_ref().map_or(path.as_str(), |(dir, _)| dir.as_str());
                let look = ctx.covers.folder(at, own.as_ref().map(|(_, f)| f), &books, tint, &root, &ctx.renderer);
                look_id(look).hash(&mut hasher);
                title.hash(&mut hasher);
                (*album
                    && (*missing > 0 || ctx.dl.collection(path).is_some())
                    && (ctx.dl.collection(path).is_some() || *count == 0))
                    .hash(&mut hasher);
                if *album {
                    hash_dl(ctx.dl.collection(path), ctx.time, &mut hasher);
                }
            }
            Cell::Item(e) => {
                6u8.hash(&mut hasher);
                let look = ctx.covers.card(e, &root, &ctx.renderer);
                look_id(look).hash(&mut hasher);
                e.title.hash(&mut hasher);
                ctx.progress.get(&e.id).is_some_and(|r| r.finished).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// A picture standing on the bottom of the card's box at (x, y), in
    /// the middle, and where it went.
    fn stand(c: &Canvas, tex: &raylib_sys::Texture2D, (w, h): (f32, f32), x: f32, y: f32) -> (f32, f32, f32, f32) {
        let (bx, by) = (x + (CARD_W - w) / 2.0, y + CARD_H - h);
        c.texture(tex, bx, by, w, h, cv::WHITE);
        (bx, by, w, h)
    }

    /// One card's book in its own shape, standing in a box that is not
    /// drawn, with its kind or finished mark, at (x, y). Without a cover
    /// it is a plain tile with an icon.
    fn card(ctx: &mut Ctx, c: &Canvas, cell: &Cell, x: f32, y: f32) -> Outline {
        let root = ctx.root();
        let tile = |ctx: &mut Ctx, tint| {
            let tex = ctx.covers.plain(tint);
            c.texture(&tex, x, y, CARD_W, CARD_H, cv::WHITE);
            Some((x, y, CARD_W, CARD_H, CARD_RADIUS))
        };
        let icon = |ctx: &mut Ctx, icon, top, bottom| {
            let tex = ctx.covers.tile(icon, CARD_W, top, bottom);
            let (bx, by, w, h) = Self::stand(c, &tex, (CARD_W, CARD_W), x, y);
            Some((bx, by, w, h, CARD_W * 0.16))
        };
        match cell {
            Cell::Continue(None) => icon(ctx, Icon::Recent, 0xffb25a, 0xe0663a),
            Cell::Continue(Some(e)) => Self::card(ctx, c, &Cell::Item(e.clone()), x, y),
            Cell::Settings => icon(ctx, Icon::Settings, 0x8a93a6, 0x454b5a),
            Cell::Remote { album, episode } => {
                let outline = Self::album_cover(ctx, c, album, &episode.title, x, y);
                let (bx, by, bw, bh, r) = outline.unwrap_or((x, y, CARD_W, CARD_H, CARD_RADIUS));
                let state = ctx.dl.wanted(album, &episode.dir);
                if state.is_none() {
                    c.fill(bx, by, bw, bh, r, alpha(cv::BLACK, 0.38));
                }
                widgets::download_badge(c, bx + 26.0, by + 26.0, 19.0, state, ctx.time, false);
                outline
            }
            Cell::Pack { album, .. } => {
                let title = ctx.index.dir_title(album, code());
                let outline = Self::album_cover(ctx, c, album, &title, x, y);
                let (bx, by, bw, bh, _) = outline.unwrap_or((x, y, CARD_W, CARD_H, CARD_RADIUS));
                let state = ctx.dl.whole(album);
                widgets::download_badge(c, bx + bw / 2.0, by + bh / 2.0, 40.0, state, ctx.time, true);
                outline
            }
            Cell::Folder { title, path, books, missing, album, count, .. } => {
                let tint = widgets::tint(path);
                let own = ctx.index.folder_cover(path).map(|(dir, f)| (dir.to_string(), f.clone()));
                let books: Vec<&Entry> = books.iter().collect();
                let at = own.as_ref().map_or(path.as_str(), |(dir, _)| dir.as_str());
                let look = ctx.covers.folder(at, own.as_ref().map(|(_, f)| f), &books, tint, &root, &ctx.renderer);
                let outline = match look {
                    Look::Picture(tex) => {
                        let (bx, by, w, h) = Self::stand(c, &tex, ctx.covers.size(&tex), x, y);
                        let radius = if own.is_some() { BOOK_RADIUS } else { CARD_RADIUS };
                        Some((bx, by, w, h, radius))
                    }
                    Look::Waiting => None,
                    Look::Plain => {
                        let outline = tile(ctx, tint);
                        Self::words(ctx, c, title, x, y);
                        outline
                    }
                };
                if *album && (*missing > 0 || ctx.dl.collection(path).is_some()) {
                    let (bx, by, _, _, _) = outline.unwrap_or((x, y, CARD_W, CARD_H, 0.0));
                    let state = ctx.dl.collection(path);
                    // Partly downloaded albums show no cloud, only what is coming.
                    if state.is_some() || *count == 0 {
                        widgets::download_badge(c, bx + 26.0, by + 26.0, 19.0, state, ctx.time, false);
                    }
                }
                outline
            }
            Cell::Item(e) => {
                let tint = widgets::tint(&e.id);
                let look = ctx.covers.card(e, &root, &ctx.renderer);
                let picture = matches!(look, Look::Picture(_));
                let outline = match look {
                    Look::Picture(tex) => {
                        let (bx, by, w, h) = Self::stand(c, &tex, ctx.covers.size(&tex), x, y);
                        Some((bx, by, w, h, BOOK_RADIUS))
                    }
                    look => {
                        let outline = tile(ctx, tint);
                        if matches!(look, Look::Plain) {
                            Self::words(ctx, c, &e.title, x, y);
                        }
                        outline
                    }
                };
                let (bx, by, bw, _, _) = outline.unwrap_or((x, y, CARD_W, CARD_H, 0.0));
                if e.kind != Kind::Book && picture {
                    c.circle(bx + 24.0, by + 24.0, 17.0, alpha(cv::BLACK, 0.5));
                    widgets::kind_icon(c, e.kind, bx + 24.0, by + 24.0, 22.0, cv::WHITE);
                }
                if ctx.progress.get(&e.id).is_some_and(|r| r.finished) {
                    widgets::check_badge(c, bx + bw - 24.0, by + 24.0, 17.0);
                }
                outline
            }
        }
    }

    /// A title written large on a plain card, for a book or folder with no
    /// picture; a leading date goes above it.
    fn words(ctx: &mut Ctx, c: &Canvas, title: &str, x: f32, y: f32) {
        const SIZE: f32 = 26.0;
        const LINE: f32 = 33.0;
        let room = CARD_W - 36.0;
        let (date, rest) = split_date(title);
        ctx.text.need(title);
        let mut lines = ctx.text.wrap(Face::Bold, rest, SIZE, room);
        if lines.len() > 5 {
            let tail = lines[4..].join(" ");
            lines.truncate(4);
            lines.push(tail);
        }
        let top = y + (CARD_H - lines.len() as f32 * LINE) / 2.0;
        for (k, line) in lines.iter().enumerate() {
            let line = ctx.text.fit(Face::Bold, line, SIZE, room);
            c.text_center(
                &ctx.text,
                Face::Bold,
                &line,
                x + CARD_W / 2.0,
                top + LINE * (k as f32 + 0.5),
                SIZE,
                cv::WHITE,
            );
        }
        if let Some(date) = date {
            c.text_center(&ctx.text, Face::Body, date, x + CARD_W / 2.0, y + 30.0, 18.0, cv::HINT);
        }
    }

    fn label(ctx: &mut Ctx, c: &Canvas, cell: &Cell, card_bottom: f32, a: f32) {
        // The name, kind, level and progress of the card in front, below it.
        let (name, about, done) = match cell {
            Cell::Folder { title, count, about, missing, path, .. } => {
                let total = count + missing;
                let about = match (total, about) {
                    (0, Some(about)) => about.clone(),
                    _ if ctx.dl.collection(path).is_some() => coming(ctx.dl.collection(path).flatten()),
                    _ if *missing == 0 => format!("{total} {}", t("books")),
                    _ if *count == 0 => format!("{total} {} · {}", t("books"), t("not_downloaded")),
                    _ => format!("{total} {} · {missing} {}", t("books"), t("n_not_downloaded")),
                };
                (title.clone(), about, None)
            }
            Cell::Remote { album, episode } => {
                let about = match ctx.dl.wanted(album, &episode.dir) {
                    Some(state) => coming(state),
                    None => format!("{} · {}", t("not_downloaded"), size(episode.size())),
                };
                (split_date(&episode.title).1.to_string(), about, None)
            }
            Cell::Pack { album, missing, total, bytes } => {
                let about = match ctx.dl.whole(album) {
                    Some(state) => coming(state),
                    None if missing == total => format!("{total} {} · {}", t("parts"), size(*bytes)),
                    None => format!("{missing} / {total} {} · {}", t("parts"), size(*bytes)),
                };
                (t("download_all").to_string(), about, None)
            }
            Cell::Continue(None) => (t("recent_sub").to_string(), t("start_reading").to_string(), None),
            Cell::Continue(Some(e)) => {
                let done =
                    ctx.progress.get(&e.id).map(|r| if r.finished { 1.0 } else { r.pct as f32 }).filter(|&p| p > 0.0);
                (t("recent_sub").to_string(), split_date(&e.title).1.to_string(), done)
            }
            Cell::Settings => (t("settings").to_string(), t("settings_sub").to_string(), None),
            Cell::Item(e) => {
                let (_, rest) = split_date(&e.title);
                let mut parts = vec![kind_label(e).to_string()];
                parts.extend(e.difficulty.clone().or_else(|| e.meta.level.clone()));
                parts.extend(e.tags.iter().take(2).cloned());
                let done =
                    ctx.progress.get(&e.id).map(|r| if r.finished { 1.0 } else { r.pct as f32 }).filter(|&p| p > 0.0);
                (rest.to_string(), parts.join(" · "), done)
            }
        };
        ctx.text.need(&name);
        ctx.text.need(&about);
        let max_w = (c.w() - 60.0).min(760.0);
        let cx = c.w() / 2.0;
        let name_y = card_bottom + 25.0;
        let about_y = name_y + 31.0;
        if let Some(p) = done {
            let color = if p >= 1.0 { cv::SUCCESS } else { cv::ACCENT };
            widgets::bar(c, cx - 100.0, about_y + 18.0, 200.0, 6.0, p, alpha(color, a));
        }
        let name = ctx.text.fit(Face::Bold, &name, 26.0, max_w);
        c.text_center(&ctx.text, Face::Bold, &name, cx, name_y, 26.0, alpha(cv::TEXT, a));
        let about = ctx.text.fit(Face::Body, &about, 19.0, max_w);
        c.text_center(&ctx.text, Face::Body, &about, cx, about_y, 19.0, alpha(cv::SUB, a));
    }

    /// Two-pass batched on-screen search keyboard (Pass 1: all shapes in one
    /// ShapeAtlas batch, Pass 2: 1 SDF focus ring, Pass 3: all text in one
    /// font batch) with full opaque background occlusion culling.
    fn draw_keys(ctx: &mut Ctx, c: &Canvas, k: &Keys) {
        c.fill(0.0, 0.0, c.w(), c.h(), 0.0, cv::rgb(0x0e1015));
        let (kx, kw) = c.column(740.0, 24.0);
        let top_y = ((c.h() - 446.0) * 0.35).max(0.0);
        let box_y = 22.0 + top_y;
        let count = if k.query.trim().is_empty() {
            t("search_hint").to_string()
        } else {
            format!("{} {}", k.found, t("results"))
        };
        let count_w = ctx.text.measure(Face::Body, &count, 20.0);
        let right = kx + kw - 18.0 - count_w;
        let query = ctx.text.fit_start(Face::Body, &k.query, 28.0, right - 24.0 - (kx + 56.0));
        let query_w = ctx.text.measure(Face::Body, &query, 28.0);

        // Precompute hit chip layout.
        let mut chips: Vec<(f32, f32, String)> = Vec::new();
        let mut cx = kx;
        for hit in &k.hits {
            ctx.text.need(hit);
            let label = ctx.text.fit(Face::Body, hit, 18.0, 240.0);
            let w = ctx.text.measure(Face::Body, &label, 18.0) + 26.0;
            if cx + w > kx + kw {
                break;
            }
            chips.push((cx, w, label));
            cx += w + 8.0;
        }

        // Precompute keyboard key geometry.
        let (kb_top, kh, gap) = (150.0 + top_y, 56.0, 8.0);
        let weight = |key: &str| if key.len() > 1 { 1.4 } else { 1.0 };
        let mut keys_geom: Vec<(f32, f32, f32, &'static str, bool)> = Vec::with_capacity(40);
        let mut focus_rect = None;
        for (r, row) in KEYS.iter().enumerate() {
            let total: f32 = row.iter().map(|key| weight(key)).sum();
            let room = kw - gap * (row.len() as f32 - 1.0);
            let y = kb_top + r as f32 * (kh + gap);
            let mut x = kx;
            for (col, &key) in row.iter().enumerate() {
                let w = room * weight(key) / total;
                let on = r == k.row && col == k.col;
                if on {
                    focus_rect = Some((x, y, w, kh));
                }
                keys_geom.push((x, y, w, key, on));
                x += w + gap;
            }
        }

        // Pass 1: ALL shapes in one ShapeAtlas batch (search bar, cursor, chips, 39 keys).
        c.fill(kx, box_y, kw, 56.0, 16.0, cv::SURFACE);
        c.line(kx + 33.0, box_y + 32.0, kx + 40.0, box_y + 39.0, 3.5, cv::SUB);
        if (ctx.time * 2.0) as i64 % 2 == 0 {
            c.fill(kx + 58.0 + query_w, box_y + 13.0, 3.0, 30.0, 1.5, cv::ACCENT);
        }
        for &(x, w, _) in &chips {
            c.fill(x, 98.0 + top_y, w, 34.0, 17.0, cv::SURFACE_HI);
        }
        for &(x, y, w, _, on) in &keys_geom {
            c.fill(x, y, w, kh, 12.0, if on { cv::ACCENT } else { cv::rgb(0x2b3039) });
        }

        // Pass 2: SDF ring (search lens) and SDF focus ring.
        c.ring(kx + 26.0, box_y + 25.0, 8.0, 11.0, 0.0, 360.0, cv::SUB);
        if let Some((fx, fy, fw, fh)) = focus_rect {
            widgets::focus_ring(ctx, c, fx, fy, fw, fh, 12.0, 1.0);
        }

        // Pass 3: ALL text labels in one font batch.
        c.text_right(&ctx.text, Face::Body, &count, kx + kw - 18.0, box_y + 28.0, 20.0, cv::ACCENT_HI);
        c.text_mid(&ctx.text, Face::Body, &query, kx + 56.0, box_y + 28.0, 28.0, cv::TEXT);
        for (x, _, label) in &chips {
            c.text_mid(&ctx.text, Face::Body, label, x + 13.0, 115.0 + top_y, 18.0, cv::HINT);
        }
        for &(x, y, w, key, on) in &keys_geom {
            let (label, sz) = if key.len() > 1 { (t(key), 20.0) } else { (key, 24.0) };
            c.text_center(
                &ctx.text,
                Face::Body,
                label,
                x + w / 2.0,
                y + kh / 2.0,
                sz,
                if on { cv::ON_ACCENT } else { cv::TEXT },
            );
        }

        widgets::hints(ctx, c, &[("A", t("type")), ("X", t("done")), ("B", t("delete"))]);
    }
}

impl Screen for Browse {
    fn text_mode(&self) -> bool {
        self.keys.is_some()
    }

    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        let dt = ctx.dt;
        self.age += dt;
        self.since += dt;
        self.refresh(ctx);
        self.pos.to(self.focus as f32);
        self.pos.step(dt);
        self.swing.step(dt);
        if self.keys.is_some() {
            return self.type_keys(ctx);
        }
        let i = &ctx.input;
        if i.pressed(Button::B) && !self.home {
            return Nav::Pop;
        }
        if i.pressed(Button::X) {
            self.keys = Some(Keys { query: String::new(), row: 0, col: 0, found: 0, hits: Vec::new() });
            return Nav::Stay;
        }
        if let Some(list) = &mut self.list {
            let rows = list_rows_for(Canvas::now().h());
            list.set_rows(rows);
            let n = self.cells.len();
            list.focus = self.focus as usize;
            list.keys(ctx, n);
            if i.pressed(Button::R) {
                list.focus = (list.focus + rows).min(n.saturating_sub(1));
            }
            if i.pressed(Button::L) {
                list.focus = list.focus.saturating_sub(rows);
            }
            list.step(dt, n);
            self.focus = list.focus as i64;
        }
        let by = if self.list.is_some() {
            0
        } else if i.pressed(Button::Right) {
            1
        } else if i.pressed(Button::Left) {
            -1
        } else if i.pressed(Button::R) {
            JUMP
        } else if i.pressed(Button::L) {
            -JUMP
        } else {
            0
        };
        let listen = i.pressed(Button::Y);
        let open = i.pressed(Button::A) || listen;
        self.step(by);
        if !open || self.cells.is_empty() {
            return Nav::Stay;
        }
        match &self.cells[self.front()] {
            Cell::Folder { name, .. } if !listen => {
                let mut path = self.path.clone();
                path.push(name.clone());
                Nav::Push(Box::new(Browse::new(ctx, path)))
            }
            Cell::Item(e) => Self::open(ctx, e.id.clone(), listen),
            Cell::Continue(Some(e)) if !listen => Self::open(ctx, e.id.clone(), false),
            Cell::Continue(_) => Nav::Push(Box::new(Recent::new(ctx))),
            Cell::Settings if !listen => Nav::Push(Box::new(Options::new(ctx))),
            Cell::Remote { album, episode } if !listen => {
                let (path, dir) = (album.clone(), episode.dir.clone());
                Self::fetch(ctx, |root| Task::Episode { root, path, dir })
            }
            Cell::Pack { album, .. } if !listen => {
                let path = album.clone();
                Self::fetch(ctx, |root| Task::Collection { root, path })
            }
            _ => Nav::Stay,
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        // Modal occlusion culling: skip drawing the carousel/list underneath
        // when the opaque search keyboard covers the entire screen.
        if let Some(k) = &self.keys {
            Self::draw_keys(ctx, c, k);
            return;
        }
        let crumbs = self.crumbs(ctx);
        let (main, rest) = match &self.query {
            Some(q) => (t("search").to_string(), format!("“{q}”")),
            None if self.home => (t("app").to_string(), String::new()),
            None => (
                crumbs.first().cloned().unwrap_or_else(|| t("shelf").to_string()),
                if crumbs.len() > 1 { format!("/ {}", crumbs[1..].join(" / ")) } else { String::new() },
            ),
        };
        let n = self.cells.len();
        let corner = if ctx.scan_mode.is_some() {
            Some(t("scanning").to_string())
        } else if ctx.dl.syncing() {
            Some(t("syncing").to_string())
        } else if n > 1 {
            Some(format!("{} / {n}", self.front() + 1))
        } else {
            None
        };
        let right = match &corner {
            Some(s) => c.text_right(&ctx.text, Face::Body, s, c.w() - 24.0, 42.0, 20.0, cv::ACCENT_HI) - 16.0,
            None => c.w() - 24.0,
        };
        widgets::title_to(ctx, c, &main, &rest, right);
        if n == 0 {
            if ctx.scan_mode.is_some() || ctx.dl.syncing() {
                widgets::message(ctx, c, if ctx.dl.syncing() { t("syncing") } else { t("scanning") }, "");
            } else {
                widgets::message(ctx, c, t("empty"), t("empty_hint"));
            }
            widgets::hints(ctx, c, &[("X", t("search")), ("B", t("back"))]);
            return;
        }

        let appear = ease_out_back(self.age / 0.4);
        let fade = ease_out_cubic(self.age / 0.25);
        if self.list.is_some() {
            self.draw_list(ctx, c, fade);
        } else {
            let wide = c.w() > 720.0;
            let card_x = c.w() / 2.0;
            let card_top = ((c.h() - 155.0 - CARD_H) * 0.5).max(58.0);
            let card_y = card_top + CARD_H / 2.0;
            for (_, key, d) in &self.shown {
                let Some(cached) = self.face_cache.get(key) else { continue };
                let (dx, scale, turn, a) = place(*d, wide);
                if a <= 0.01 {
                    continue;
                }
                let near = (1.0 - d.abs()).max(0.0);
                let s = scale * lerp(0.86, 1.0, appear);
                let turn = turn + self.swing.value * near;
                let (cx, cy) = (card_x + dx, card_y);
                // The shadow falls under the book itself, not its box.
                if let (true, Some((bx, by, bw, bh, r))) = (near > 0.0, cached.outline) {
                    let (ox, oy) = ((bx - PAD - CARD_W / 2.0) * s, (by - PAD - CARD_H / 2.0) * s);
                    widgets::shadow(ctx, c, cx + ox, cy + oy, bw * s, bh * s, r * s, 12.0, 0.8 * near * fade);
                }
                let (w, h) = ((CARD_W + 2.0 * PAD) * s, (CARD_H + 2.0 * PAD) * s);
                c.turned(&cached.target.rt.texture, cx, cy, w, h, turn, alpha(cv::WHITE, a * fade), true);
            }
            let cells = std::mem::take(&mut self.cells);
            let front = &cells[self.front_of(cells.len())];
            Self::label(ctx, c, front, card_top + CARD_H, ease_out_cubic(self.since / 0.22) * fade);
            self.cells = cells;
        }

        let front = &self.cells[self.front_of(n)];
        let open = match front {
            Cell::Folder { .. } | Cell::Settings => t("open"),
            Cell::Remote { .. } => t("download"),
            Cell::Pack { .. } => t("download_all"),
            Cell::Continue(Some(_)) => t("continue"),
            Cell::Continue(None) => t("recent"),
            Cell::Item(e) if e.transcript => t("read_along"),
            Cell::Item(e) if e.kind == Kind::Video => t("watch"),
            Cell::Item(e) if e.kind == Kind::Album => t("listen"),
            Cell::Item(_) => t("read"),
        };
        let mut hints = vec![("A", open)];
        match front {
            Cell::Item(e) if e.kind != Kind::Video && (e.kind != Kind::Album || e.transcript) => {
                hints.push(("Y", t("listen")))
            }
            Cell::Continue(Some(_)) => hints.push(("Y", t("recent"))),
            _ => {}
        }
        hints.push(("X", t("search")));
        if let Some(list) = &self.list {
            if n > list.rows() {
                hints.push(("L R", t("page_turn")));
            }
        } else if n > JUMP as usize {
            hints.push(("L R", t("jump")));
        }
        if !self.home {
            hints.push(("B", t("back")));
        }
        widgets::hints(ctx, c, &hints);
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        if self.home {
            // The book last read may have changed.
            self.generation = None;
        }
        self.refresh(ctx);
    }

    /// Prepares cached off-screen card faces for the visible carousel cards,
    /// repainting a target ONLY when its content/download/ring signature changed.
    fn prepare(&mut self, ctx: &mut Ctx, c: &Canvas) {
        if self.list.is_some() || self.keys.is_some() {
            self.shown.clear();
            return;
        }
        let wide = c.w() > 720.0;
        self.shown = self.visible(wide);
        let scale = c.px_scale();
        let (w, h) = (
            ((CARD_W + 2.0 * PAD) * scale).round().max(1.0) as u32,
            ((CARD_H + 2.0 * PAD) * scale).round().max(1.0) as u32,
        );
        let tc = Canvas::for_target(CARD_W + 2.0 * PAD, CARD_H + 2.0 * PAD, scale);
        self.cache_tick += 1;
        let tick = self.cache_tick;
        let cells = std::mem::take(&mut self.cells);
        for &(i, ref key, d) in &self.shown {
            let ring = (1.0 - d.abs() * 2.5).clamp(0.0, 1.0);
            // Quantize ring to 32 steps so micro spring tails don't trigger repaints.
            let ring_q = (ring * 32.0).round() as u8;
            let cell = &cells[i];
            let sig = Self::face_signature(ctx, cell, w, h, ring_q);
            let needs_paint = match self.face_cache.get_mut(key) {
                Some(entry)
                    if entry.sig == sig && entry.target.width() == w as i32 && entry.target.height() == h as i32 =>
                {
                    entry.used = tick;
                    false
                }
                _ => true,
            };
            if needs_paint {
                let mut target = match self.face_cache.remove(key) {
                    Some(old) if old.target.width() == w as i32 && old.target.height() == h as i32 => old.target,
                    _ => Target::new(w, h),
                };
                let mut outline = None;
                let ring_v = ring_q as f32 / 32.0;
                target.paint(cv::CLEAR, || {
                    outline = Self::card(ctx, &tc, cell, PAD, PAD);
                    if let (true, Some((bx, by, bw, bh, r))) = (ring_v > 0.0, outline) {
                        widgets::focus_ring(ctx, &tc, bx, by, bw, bh, r, ring_v);
                    }
                });
                self.face_cache.insert(key.clone(), CachedFace { target, sig, outline, used: tick });
            }
        }
        self.cells = cells;
        if self.face_cache.len() > FACE_CACHE_MAX {
            let mut order: Vec<(String, u64)> =
                self.face_cache.iter().filter(|(_, v)| v.used < tick).map(|(k, v)| (k.clone(), v.used)).collect();
            order.sort_by_key(|&(_, u)| u);
            let drop_count = self.face_cache.len().saturating_sub(FACE_CACHE_MAX);
            for (k, _) in order.into_iter().take(drop_count) {
                self.face_cache.remove(&k);
            }
        }
    }
}

impl Browse {
    /// The cover of the album at `album`, for one of its episodes not
    /// downloaded yet, else `title` on a plain card.
    fn album_cover(ctx: &mut Ctx, c: &Canvas, album: &str, title: &str, x: f32, y: f32) -> Outline {
        let root = ctx.root();
        let tint = widgets::tint(album);
        let own = ctx.index.folder_cover(album).map(|(dir, f)| (dir.to_string(), f.clone()));
        let at = own.as_ref().map_or(album, |(dir, _)| dir.as_str());
        match ctx.covers.folder(at, own.as_ref().map(|(_, f)| f), &[], tint, &root, &ctx.renderer) {
            Look::Picture(tex) => {
                let (bx, by, w, h) = Self::stand(c, &tex, ctx.covers.size(&tex), x, y);
                Some((bx, by, w, h, BOOK_RADIUS))
            }
            Look::Waiting => None,
            Look::Plain => {
                let tex = ctx.covers.plain(tint);
                c.texture(&tex, x, y, CARD_W, CARD_H, cv::WHITE);
                Self::words(ctx, c, title, x, y);
                Some((x, y, CARD_W, CARD_H, CARD_RADIUS))
            }
        }
    }

    /// Queues a download in the library folder, which goes on in the
    /// background while the shelf is browsed.
    fn fetch(ctx: &mut Ctx, task: impl FnOnce(std::path::PathBuf) -> Task) -> Nav {
        let root = ctx.root();
        let _ = std::fs::create_dir_all(&root);
        ctx.downloads.push(task(root));
        ctx.toast(t("download_started"));
        Nav::Stay
    }

    /// The folder's cover on the left, with its title and how much is in
    /// it, and its items as a list on the right (batched shapes + text).
    fn draw_list(&self, ctx: &mut Ctx, c: &Canvas, fade: f32) {
        let Some(list) = &self.list else { return };
        let here = self.path.join("/");
        let title = ctx.index.dir_title(&here, code());
        let (frame_x, frame_w) = c.column(960.0, 22.0);
        let (cx, cy) = (frame_x, 68.0);
        Self::album_cover(ctx, c, &here, &title, cx, cy);
        let episodes = self.cells.iter().filter(|c| !matches!(c, Cell::Pack { .. })).count();
        let missing = self.cells.iter().filter(|c| matches!(c, Cell::Remote { .. })).count();
        let about = match missing {
            0 => format!("{episodes} {}", t("parts")),
            m => format!("{}/{episodes} {}", episodes - m, t("parts_downloaded")),
        };
        ctx.text.need(&title);
        ctx.text.need(&about);
        let mid = cx + CARD_W / 2.0;
        let mut lines = ctx.text.wrap(Face::Bold, &title, 21.0, CARD_W + 16.0);
        if lines.len() > 2 {
            let rest = lines[1..].join(" ");
            lines.truncate(1);
            lines.push(rest);
        }
        let mut ly = cy + CARD_H + 21.0;
        for line in &lines {
            let line = ctx.text.fit(Face::Bold, line, 21.0, CARD_W + 16.0);
            c.text_center(&ctx.text, Face::Bold, &line, mid, ly, 21.0, alpha(cv::TEXT, fade));
            ly += 23.0;
        }
        let about = ctx.text.fit(Face::Body, &about, 18.0, CARD_W + 16.0);
        c.text_center(&ctx.text, Face::Body, &about, mid, ly + 2.0, 18.0, alpha(cv::SUB, fade));

        let n = self.cells.len();
        let has_scroll = n > list.rows();
        let x = cx + CARD_W + 22.0;
        let w = (frame_x + frame_w - x - if has_scroll { 12.0 } else { 0.0 }).max(240.0);
        let h = LIST_ROW - 8.0;
        let clip_h = (c.h() - LIST_TOP - 54.0).max(LIST_ROW);
        c.clip(x - 8.0, LIST_TOP - 6.0, w + 24.0, clip_h + 6.0);

        let vis = list.visible(n);
        let start = vis.start;
        let hy = list.bar_y(LIST_TOP, LIST_ROW);

        // Pass 1: all row card fills + badges/icons in one ShapeAtlas batch.
        c.fill(x, hy, w, h, 16.0, alpha(cv::SURFACE_HI, 0.92 * fade));
        let mut row_texts: Vec<(f32, f32, f32, String, String, raylib_sys::Color, f32)> = Vec::new();
        for k in vis {
            let shown = ease_out_cubic((self.age - 0.04 * (k - start) as f32) / 0.35) * fade;
            let y = list.y(k, LIST_TOP, LIST_ROW);
            let dx = (1.0 - shown) * 40.0;
            if k != list.focus {
                c.fill(x + dx, y, w, h, 16.0, alpha(cv::SURFACE, 0.55 * shown));
            }
            let (bx, by) = (x + w - 30.0 + dx, y + h / 2.0);
            match &self.cells[k] {
                Cell::Remote { album, episode } => {
                    widgets::download_badge(c, bx, by, 17.0, ctx.dl.wanted(album, &episode.dir), ctx.time, false)
                }
                Cell::Pack { album, .. } => {
                    widgets::download_badge(c, bx, by, 18.0, ctx.dl.whole(album), ctx.time, true)
                }
                Cell::Item(e) if ctx.progress.get(&e.id).is_some_and(|r| r.finished) => {
                    widgets::check_badge(c, bx, by, 15.0)
                }
                Cell::Item(e) => widgets::kind_icon(c, e.kind, bx, by, 26.0, alpha(cv::FAINT, shown)),
                _ => {}
            }
            let (name, about, color, dim) = Self::row(ctx, &self.cells[k]);
            ctx.text.need(&name);
            ctx.text.need(&about);
            let room = w - 18.0 - 56.0;
            let a = shown * if dim { 0.62 } else { 1.0 };
            let name = ctx.text.fit(Face::Bold, &name, 22.0, room);
            let about = ctx.text.fit(Face::Body, &about, 17.0, room);
            row_texts.push((x + 18.0 + dx, y, a, name, about, color, shown));
        }

        // Pass 2: SDF focus ring.
        widgets::focus_ring(ctx, c, x, hy, w, h, 16.0, fade);

        // Pass 3: all row text in one font batch.
        for (tx, y, a, name, about, color, shown) in &row_texts {
            c.text_mid(&ctx.text, Face::Bold, name, *tx, y + 19.0, 22.0, alpha(cv::TEXT, *a));
            c.text_mid(&ctx.text, Face::Body, about, *tx, y + 41.0, 17.0, alpha(*color, *shown));
        }
        c.unclip();
        if has_scroll {
            widgets::scrollbar(c, x + w + 8.0, LIST_TOP, clip_h - 4.0, list.scroll_pos(), list.rows(), n, fade);
        }
    }

    /// A list row's name, the line under it and its colour, and whether
    /// it is dimmed for not being downloaded.
    fn row(ctx: &Ctx, cell: &Cell) -> (String, String, raylib_sys::Color, bool) {
        match cell {
            Cell::Item(e) => {
                let name = split_date(&e.title).1.to_string();
                match ctx.progress.get(&e.id) {
                    Some(r) if r.finished => (name, t("finished").to_string(), cv::SUCCESS, false),
                    Some(r) if r.pct > 0.0 => (name, format!("{}%", (r.pct * 100.0).round()), cv::ACCENT_HI, false),
                    _ => (name, kind_label(e).to_string(), cv::SUB, false),
                }
            }
            Cell::Remote { album, episode } => {
                let name = split_date(&episode.title).1.to_string();
                match ctx.dl.wanted(album, &episode.dir) {
                    Some(state) => (name, coming(state), cv::ACCENT_HI, true),
                    None => (name, format!("{} · {}", t("not_downloaded"), size(episode.size())), cv::FAINT, true),
                }
            }
            Cell::Pack { album, missing, total, bytes } => {
                let about = match ctx.dl.whole(album) {
                    Some(state) => coming(state),
                    None if missing == total => format!("{total} {} · {}", t("parts"), size(*bytes)),
                    None => format!("{missing} / {total} {} · {}", t("parts"), size(*bytes)),
                };
                (t("download_all").to_string(), about, cv::ACCENT_HI, false)
            }
            _ => (String::new(), String::new(), cv::SUB, false),
        }
    }
}

/// Whether a cell has no cover of its own, and so shows its folder's.
fn shares_cover(cell: &Cell) -> bool {
    match cell {
        Cell::Item(e) => e.cover.is_none() && (e.transcript || (e.pdf.is_none() && e.pages.is_empty())),
        Cell::Remote { episode, .. } => {
            !episode.files.iter().any(|f| f.name.rsplit_once('.').is_some_and(|(s, _)| s.eq_ignore_ascii_case("cover")))
        }
        Cell::Pack { .. } => true,
        _ => false,
    }
}

/// How far a download is, in words: waiting, or a percentage.
fn coming(state: Option<f32>) -> String {
    match state {
        Some(f) => format!("{} {}%", t("downloading"), (f * 100.0).floor() as u32),
        None => t("waiting").to_string(),
    }
}
