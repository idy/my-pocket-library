//! The shelf, browsed by the library's own folders as a row of tall cards
//! that turns like a carousel: the card in front is large, the ones beside
//! it smaller and turned toward it, and its name, kind, level and progress
//! are written below it. Left and Right turn one card and L and R ten; a
//! row of four or more goes round without end. Folders come first; a
//! folder's card shows its own `cover.jpg` or `cover.png`, else its first
//! books' covers fanned out. X searches the whole library, by title,
//! folder, tag and level, on an on-screen keyboard.

use super::app::{open_entry, Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::covers::{Look, BOOK_RADIUS, CARD_H, CARD_RADIUS, CARD_W};
use super::gfx::Target;
use super::input::Button;
use super::text::Face;
use super::widgets;
use shelf::anim::{ease_out_back, ease_out_cubic, lerp, Spring};
use shelf::i18n::t;
use shelf::index::Entry;
use shelf::library::Kind;

/// The middle of the card in front.
const CARD_X: f32 = 320.0;
const CARD_Y: f32 = 58.0 + CARD_H / 2.0;
/// Room around a card's picture for its focus ring.
const PAD: f32 = 8.0;
/// A card `0`, `1`, `2` and `3` places from the front: how far aside it
/// is, its scale, how far it is turned and how much it shows.
const PLACES: [(f32, f32, f32, f32); 4] =
    [(0.0, 1.0, 0.0, 1.0), (196.0, 0.74, 24.0, 0.62), (318.0, 0.56, 34.0, 0.26), (400.0, 0.5, 40.0, 0.0)];
/// A row this long or longer goes round.
const WRAP: usize = 4;
const JUMP: i64 = 10;
/// The on-screen keyboard, with the three word keys last.
const KEYS: [&[&str]; 4] = [
    &["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"],
    &["K", "L", "M", "N", "O", "P", "Q", "R", "S", "T"],
    &["U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3"],
    &["4", "5", "6", "7", "8", "9", "space", "delete", "done"],
];
const QUERY_MAX: usize = 24;

enum Cell {
    /// A folder, its path, how many items it holds and its first few.
    Folder { name: String, path: String, count: usize, books: Vec<Entry> },
    Item(Entry),
}

/// Where a card's book was drawn in its box, and its corner radius: what
/// the focus ring and the shadow follow. A fan of books has none.
type Outline = Option<(f32, f32, f32, f32, f32)>;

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
    /// The cards drawn this frame, far ones first: each cell and its place.
    shown: Vec<(usize, f32)>,
    faces: Vec<Target>,
    outlines: Vec<Outline>,
}

/// Where a card `d` places from the front is drawn: its offset from the
/// middle, scale, turn in degrees and opacity.
fn place(d: f32) -> (f32, f32, f32, f32) {
    let a = d.abs().min(3.0);
    let i = (a.floor() as usize).min(2);
    let f = a - i as f32;
    let (p, q) = (PLACES[i], PLACES[i + 1]);
    let side = if d < 0.0 { -1.0 } else { 1.0 };
    (lerp(p.0, q.0, f) * side, lerp(p.1, q.1, f), -lerp(p.2, q.2, f) * side, lerp(p.3, q.3, f))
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
    let mut found: Vec<Entry> = ctx
        .index
        .present()
        .filter(|e| {
            let level = e.difficulty.as_deref().or(e.meta.level.as_deref()).unwrap_or("");
            let hay = format!("{} {} {} {level}", e.title, e.path, e.tags.join(" ")).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .cloned()
        .collect();
    found.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
    found
}

impl Browse {
    pub fn new(ctx: &Ctx, path: Vec<String>) -> Browse {
        Self::make(ctx, path, None)
    }

    fn search(ctx: &Ctx, query: String) -> Browse {
        Self::make(ctx, Vec::new(), Some(query))
    }

    fn make(ctx: &Ctx, path: Vec<String>, query: Option<String>) -> Browse {
        let mut b = Browse {
            path,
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
            faces: Vec::new(),
            outlines: Vec::new(),
        };
        b.refresh(ctx);
        b
    }

    fn wraps(&self) -> bool {
        self.cells.len() >= WRAP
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
        self.cells = match &self.query {
            Some(query) => matches(ctx, query).into_iter().map(Cell::Item).collect(),
            None => self.read_folder(ctx),
        };
        let n = self.cells.len() as i64;
        if n > 0 && !self.wraps() {
            self.focus = self.focus.rem_euclid(n);
        }
        if first || !self.wraps() {
            self.pos.snap(self.focus as f32);
        }
    }

    fn read_folder(&self, ctx: &Ctx) -> Vec<Cell> {
        let depth = self.path.len();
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
        folders.sort_by(|a, b| shelf::natural::compare(&a.0, &b.0));
        items.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
        let here = self.path.join("/");
        folders
            .into_iter()
            .map(|(name, count, mut books)| {
                books.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
                books.truncate(6);
                let path = if here.is_empty() { name.clone() } else { format!("{here}/{name}") };
                Cell::Folder { name, path, count, books }
            })
            .chain(items.into_iter().map(Cell::Item))
            .collect()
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
    fn visible(&self) -> Vec<(usize, f32)> {
        let n = self.cells.len();
        let p = self.pos.value;
        let mut out: Vec<(usize, f32)> = (0..n)
            .map(|i| {
                let mut d = i as f32 - p;
                if self.wraps() {
                    let nf = n as f32;
                    d = d.rem_euclid(nf);
                    if d > nf / 2.0 {
                        d -= nf;
                    }
                }
                (i, d)
            })
            .filter(|(_, d)| d.abs() < 2.95)
            .collect();
        out.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        out
    }

    fn type_keys(&mut self, ctx: &mut Ctx) -> Nav {
        let i = &ctx.input;
        let (left, right, up, down) =
            (i.pressed(Button::Left), i.pressed(Button::Right), i.pressed(Button::Up), i.pressed(Button::Down));
        let (a, b, x) = (i.pressed(Button::A), i.pressed(Button::B), i.pressed(Button::X));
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
        let mut finish = x;
        let mut changed = false;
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
        if b {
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
        let root = ctx.root().unwrap_or_default();
        let tile = |ctx: &mut Ctx, tint| {
            let tex = ctx.covers.plain(tint);
            c.texture(&tex, x, y, CARD_W, CARD_H, cv::WHITE);
            Some((x, y, CARD_W, CARD_H, CARD_RADIUS))
        };
        match cell {
            Cell::Folder { name, path, books, .. } => {
                let tint = widgets::tint(path);
                let own = ctx.index.folder_cover(path).map(|(dir, f)| (dir.to_string(), f.clone()));
                let books: Vec<&Entry> = books.iter().collect();
                let at = own.as_ref().map_or(path.as_str(), |(dir, _)| dir.as_str());
                let look = ctx.covers.folder(at, own.as_ref().map(|(_, f)| f), &books, &root, &ctx.renderer);
                match look {
                    Look::Picture(tex) => {
                        let (bx, by, w, h) = Self::stand(c, &tex, ctx.covers.size(&tex), x, y);
                        own.map(|_| (bx, by, w, h, BOOK_RADIUS))
                    }
                    Look::Waiting => None,
                    Look::Plain => {
                        let outline = tile(ctx, tint);
                        Self::words(ctx, c, name, x, y);
                        outline
                    }
                }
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
            c.text_center(&ctx.text, Face::Bold, &line, x + CARD_W / 2.0, top + LINE * (k as f32 + 0.5), SIZE, cv::WHITE);
        }
        if let Some(date) = date {
            c.text_center(&ctx.text, Face::Body, date, x + CARD_W / 2.0, y + 30.0, 18.0, cv::HINT);
        }
    }

    fn label(ctx: &mut Ctx, c: &Canvas, cell: &Cell, a: f32) {
        // The name, kind, level and progress of the card in front, below it.
        let (name, about, done) = match cell {
            Cell::Folder { name, count, .. } => (name.clone(), format!("{count} {}", t("books")), None),
            Cell::Item(e) => {
                let (_, rest) = split_date(&e.title);
                let mut parts = vec![kind_label(e).to_string()];
                parts.extend(e.difficulty.clone().or_else(|| e.meta.level.clone()));
                parts.extend(e.tags.iter().take(2).cloned());
                let done = ctx.progress.get(&e.id).map(|r| if r.finished { 1.0 } else { r.pct as f32 }).filter(|&p| p > 0.0);
                (rest.to_string(), parts.join(" · "), done)
            }
        };
        ctx.text.need(&name);
        ctx.text.need(&about);
        let name = ctx.text.fit(Face::Bold, &name, 26.0, 580.0);
        c.text_center(&ctx.text, Face::Bold, &name, cv::W / 2.0, 350.0, 26.0, alpha(cv::TEXT, a));
        let about = ctx.text.fit(Face::Body, &about, 19.0, 580.0);
        c.text_center(&ctx.text, Face::Body, &about, cv::W / 2.0, 381.0, 19.0, alpha(cv::SUB, a));
        if let Some(p) = done {
            let color = if p >= 1.0 { cv::SUCCESS } else { cv::ACCENT };
            widgets::bar(c, cv::W / 2.0 - 100.0, 399.0, 200.0, 6.0, p, alpha(color, a));
        }
    }

    fn draw_keys(ctx: &mut Ctx, c: &Canvas, k: &Keys) {
        c.fill(0.0, 0.0, cv::W, cv::H, 0.0, alpha(cv::rgb(0x0e1015), 0.96));
        c.fill(24.0, 22.0, 592.0, 56.0, 16.0, cv::SURFACE);
        c.ring(50.0, 47.0, 8.0, 11.0, 0.0, 360.0, cv::SUB);
        c.line(57.0, 54.0, 64.0, 61.0, 3.5, cv::SUB);
        let count = if k.query.trim().is_empty() {
            t("search_hint").to_string()
        } else {
            format!("{} {}", k.found, t("results"))
        };
        let right = c.text_right(&ctx.text, Face::Body, &count, cv::W - 42.0, 50.0, 20.0, cv::ACCENT_HI);
        let query = ctx.text.fit_start(Face::Body, &k.query, 28.0, right - 24.0 - 80.0);
        let w = c.text_mid(&ctx.text, Face::Body, &query, 80.0, 50.0, 28.0, cv::TEXT);
        if (ctx.time * 2.0) as i64 % 2 == 0 {
            c.fill(82.0 + w, 35.0, 3.0, 30.0, 1.5, cv::ACCENT);
        }
        let mut x = 24.0;
        for hit in &k.hits {
            ctx.text.need(hit);
            let label = ctx.text.fit(Face::Body, hit, 18.0, 240.0);
            let w = ctx.text.measure(Face::Body, &label, 18.0) + 26.0;
            if x + w > cv::W - 24.0 {
                break;
            }
            c.fill(x, 98.0, w, 34.0, 17.0, cv::SURFACE_HI);
            c.text_mid(&ctx.text, Face::Body, &label, x + 13.0, 115.0, 18.0, cv::HINT);
            x += w + 8.0;
        }
        let (top, h, gap) = (150.0, 56.0, 8.0);
        let weight = |key: &str| if key.len() > 1 { 1.4 } else { 1.0 };
        for (r, row) in KEYS.iter().enumerate() {
            let total: f32 = row.iter().map(|key| weight(key)).sum();
            let room = cv::W - 48.0 - gap * (row.len() as f32 - 1.0);
            let y = top + r as f32 * (h + gap);
            let mut x = 24.0;
            for (col, &key) in row.iter().enumerate() {
                let w = room * weight(key) / total;
                let on = r == k.row && col == k.col;
                c.fill(x, y, w, h, 12.0, if on { cv::ACCENT } else { cv::rgb(0x2b3039) });
                if on {
                    widgets::focus_ring(ctx, c, x, y, w, h, 12.0, 1.0);
                }
                let (label, size) = if key.len() > 1 { (t(key), 20.0) } else { (key, 24.0) };
                c.text_center(&ctx.text, Face::Body, label, x + w / 2.0, y + h / 2.0, size, if on { cv::ON_ACCENT } else { cv::TEXT });
                x += w + gap;
            }
        }
        widgets::hints(ctx, c, &[("A", t("type")), ("X", t("done")), ("B", t("delete"))]);
    }
}

impl Screen for Browse {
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
        if i.pressed(Button::B) {
            return Nav::Pop;
        }
        if i.pressed(Button::X) {
            self.keys = Some(Keys { query: String::new(), row: 0, col: 0, found: 0, hits: Vec::new() });
            return Nav::Stay;
        }
        let by = if i.pressed(Button::Right) {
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
            Cell::Item(e) => {
                let id = e.id.clone();
                match open_entry(ctx, &id, listen) {
                    Some(screen) => Nav::Push(screen),
                    None => Nav::Stay,
                }
            }
            _ => Nav::Stay,
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let (main, rest) = match &self.query {
            Some(q) => (t("search").to_string(), format!("“{q}”")),
            None => (
                self.path.first().cloned().unwrap_or_else(|| t("shelf").to_string()),
                if self.path.len() > 1 { format!("/ {}", self.path[1..].join(" / ")) } else { String::new() },
            ),
        };
        let n = self.cells.len();
        let corner = if ctx.scan_mode.is_some() {
            Some(t("scanning").to_string())
        } else if n > 1 {
            Some(format!("{} / {n}", self.front() + 1))
        } else {
            None
        };
        let right = match &corner {
            Some(s) => c.text_right(&ctx.text, Face::Body, s, cv::W - 24.0, 42.0, 20.0, cv::ACCENT_HI) - 16.0,
            None => cv::W - 24.0,
        };
        widgets::title_to(ctx, c, &main, &rest, right);
        if n == 0 {
            if ctx.root().is_none() || !ctx.online() {
                widgets::message(ctx, c, t("offline"), t("offline_hint"));
            } else if ctx.scan_mode.is_some() {
                widgets::message(ctx, c, t("scanning"), "");
            } else {
                widgets::message(ctx, c, t("empty"), t("empty_hint"));
            }
            if self.keys.is_none() {
                widgets::hints(ctx, c, &[("X", t("search")), ("B", t("back"))]);
            }
        } else {
            let appear = ease_out_back(self.age / 0.4);
            let fade = ease_out_cubic(self.age / 0.25);
            for (k, &(_, d)) in self.shown.iter().enumerate() {
                let Some(face) = self.faces.get(k) else { continue };
                let (dx, scale, turn, a) = place(d);
                let near = (1.0 - d.abs()).max(0.0);
                let s = scale * lerp(0.86, 1.0, appear);
                let turn = turn + self.swing.value * near;
                let (cx, cy) = (CARD_X + dx, CARD_Y);
                // The shadow falls under the book itself, not its box.
                if let (true, Some(Some((bx, by, bw, bh, r)))) = (near > 0.0, self.outlines.get(k)) {
                    let (ox, oy) = ((bx - PAD - CARD_W / 2.0) * s, (by - PAD - CARD_H / 2.0) * s);
                    widgets::shadow(ctx, c, cx + ox, cy + oy, bw * s, bh * s, r * s, 12.0, 0.8 * near * fade);
                }
                let (w, h) = ((CARD_W + 2.0 * PAD) * s, (CARD_H + 2.0 * PAD) * s);
                c.turned(&face.rt.texture, cx, cy, w, h, turn, alpha(cv::WHITE, a * fade), true);
            }
            let cells = std::mem::take(&mut self.cells);
            let front = &cells[self.front_of(cells.len())];
            Self::label(ctx, c, front, ease_out_cubic(self.since / 0.22) * fade);
            let open = match front {
                Cell::Folder { .. } => t("open"),
                Cell::Item(e) if e.kind == Kind::Video => t("watch"),
                Cell::Item(e) if e.kind == Kind::Album => t("listen"),
                Cell::Item(_) => t("read"),
            };
            let mut hints = vec![("A", open)];
            if matches!(front, Cell::Item(e) if e.kind != Kind::Album) {
                hints.push(("Y", t("listen")));
            }
            hints.push(("X", t("search")));
            if n > JUMP as usize {
                hints.push(("L R", t("jump")));
            }
            hints.push(("B", t("back")));
            self.cells = cells;
            if self.keys.is_none() {
                widgets::hints(ctx, c, &hints);
            }
        }
        if let Some(k) = &self.keys {
            Self::draw_keys(ctx, c, k);
        }
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.refresh(ctx);
    }

    /// Paints the cards near the front, each into its own picture, so each
    /// can turn as one piece.
    fn prepare(&mut self, ctx: &mut Ctx, scale: f32) {
        self.shown = self.visible();
        let (w, h) = (((CARD_W + 2.0 * PAD) * scale).round() as u32, ((CARD_H + 2.0 * PAD) * scale).round() as u32);
        let tc = Canvas::for_target(scale);
        let cells = std::mem::take(&mut self.cells);
        self.outlines.clear();
        for (k, &(i, d)) in self.shown.iter().enumerate() {
            if self.faces.get(k).is_none_or(|f| f.width() != w as i32) {
                let face = Target::new(w, h);
                if k < self.faces.len() {
                    self.faces[k] = face;
                } else {
                    self.faces.push(face);
                }
            }
            let ring = (1.0 - d.abs() * 2.5).clamp(0.0, 1.0);
            let cell = &cells[i];
            let mut outline = None;
            self.faces[k].paint(cv::CLEAR, || {
                outline = Self::card(ctx, &tc, cell, PAD, PAD);
                if let (true, Some((bx, by, bw, bh, r))) = (ring > 0.0, outline) {
                    widgets::focus_ring(ctx, &tc, bx, by, bw, bh, r, ring);
                }
            });
            self.outlines.push(outline);
        }
        self.cells = cells;
    }
}
