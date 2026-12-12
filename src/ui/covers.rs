//! Pictures for the shelf, made off the main thread and kept as textures:
//! each item's cover (`cover.jpg` or `cover.png`, else the first page),
//! scaled once and cached as a PNG under `cache/covers` in the content folder,
//! which can be deleted at any time; the cards drawn from those covers; and
//! the fixed pictures of the home screen. Textures not drawn for a while
//! are let go.

use super::gfx::{self, Job, Loader, Pixels};
use raylib_sys::{Color, Texture2D};
use shelf::art::{self, Rgba};
use shelf::index::{Entry, FolderCover};
use shelf::pdf::{self, Fit, Renderer, Reply};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// PDF render tags for covers start here; lower tags are the reader's.
pub const TAG_BASE: u64 = 1 << 40;
const RAW: (u32, u32) = (320, 240);
/// The shelf's cards are tall, 3:4, as covers are.
pub const CARD_W: f32 = 200.0;
pub const CARD_H: f32 = 267.0;
pub const CARD_RADIUS: f32 = 20.0;
/// A book's corners, rounded a little as a real cover's are.
pub const BOOK_RADIUS: f32 = 8.0;
/// How far a focus ring reaches outside what it surrounds.
pub const RING_PAD: f32 = 4.0;
const KEEP: usize = 48;
const KEEP_RAW: usize = 40;

enum State<T> {
    Waiting,
    Ready(T),
    None,
}

struct Slot<T> {
    state: State<T>,
    used: u64,
}

/// A card's picture, or why there is none yet.
#[derive(Clone, Copy)]
pub enum Look {
    Waiting,
    Picture(Texture2D),
    /// Nothing to show: draw the plain card.
    Plain,
}

pub fn rgba(c: Color) -> Rgba {
    Rgba(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, c.a as f32 / 255.0)
}

/// The muted shade of an item's colour that cards are painted in.
pub fn muted(tint: Color) -> Rgba {
    rgba(tint).mix(art::BASE, 0.5)
}

pub struct Covers {
    dir: PathBuf,
    scale: f32,
    raw: HashMap<String, Slot<Arc<Pixels>>>,
    made: HashMap<String, Slot<Texture2D>>,
    fixed: HashMap<String, Texture2D>,
    loader: Loader,
    tags: HashMap<u64, String>,
    next_tag: u64,
    /// Files and drawings started this frame; a few per frame keep the
    /// screen moving smoothly.
    budget: usize,
    tasks: usize,
    frame: u64,
}

impl Covers {
    pub fn new(base: &Path, scale: f32) -> Covers {
        Covers {
            dir: base.join("cache").join("covers"),
            scale: scale.clamp(1.0, 3.0),
            raw: HashMap::new(),
            made: HashMap::new(),
            fixed: HashMap::new(),
            loader: Loader::start(),
            tags: HashMap::new(),
            next_tag: TAG_BASE,
            budget: 0,
            tasks: 0,
            frame: 0,
        }
    }

    /// Resizes generated covers and fixed tiles when the desktop window's scale
    /// or DPI changes meaningfully.
    pub fn resize(&mut self, scale: f32) {
        let clamped = scale.clamp(1.0, 3.0);
        if (clamped - self.scale).abs() < 0.15 {
            return;
        }
        self.scale = clamped;
        for (_, slot) in self.made.drain() {
            if let State::Ready(t) = slot.state {
                gfx::unload(t);
            }
        }
        for (_, tex) in self.fixed.drain() {
            gfx::unload(tex);
        }
    }

    /// Logical units as texture pixels.
    fn px(&self, v: f32) -> u32 {
        (v * self.scale).round().max(1.0) as u32
    }

    /// Starts a frame: takes finished pictures and PDF replies, and lets go
    /// of the ones not drawn for longest.
    pub fn update(&mut self, replies: &mut Vec<Reply>) {
        self.frame += 1;
        self.budget = 3;
        self.tasks = 2;
        let frame = self.frame;
        for done in self.loader.done() {
            if let Some(id) = done.key.strip_prefix("raw:") {
                let state = done.pixels.map_or(State::None, |p| State::Ready(Arc::new(p)));
                self.raw.insert(id.to_string(), Slot { state, used: frame });
            } else {
                let state = done
                    .pixels
                    .map_or(State::None, |p| State::Ready(gfx::texture_from_rgba(p.width, p.height, &p.rgba)));
                if let Some(Slot { state: State::Ready(old), .. }) = self.made.insert(done.key, Slot { state, used: frame })
                {
                    gfx::unload(old);
                }
            }
        }
        replies.retain(|reply| {
            let (request, image) = match reply {
                Reply::Page { request, image } => (request, Some(image)),
                Reply::Failed { request, .. } => (request, None),
                Reply::Pages { .. } => return true,
            };
            let Some(id) = self.tags.remove(&request.tag) else { return true };
            let state = match image {
                Some(img) => {
                    let pixels = Pixels { width: img.width, height: img.height, rgba: img.rgba.clone() };
                    self.loader.send(Job::Save { path: self.dir.join(format!("{id}.page.png")), pixels: pixels.clone() });
                    State::Ready(Arc::new(pixels))
                }
                None => State::None,
            };
            self.raw.insert(id, Slot { state, used: frame });
            false
        });
        for key in stale(&self.made, KEEP, frame) {
            if let Some(Slot { state: State::Ready(t), .. }) = self.made.remove(&key) {
                gfx::unload(t);
            }
        }
        for key in stale(&self.raw, KEEP_RAW, frame) {
            self.raw.remove(&key);
        }
    }

    /// The entry's scaled cover pixels, asking for them when not there yet.
    fn raw(&mut self, entry: &Entry, root: &Path, renderer: &Renderer) -> State<Arc<Pixels>> {
        if !self.raw.contains_key(&entry.id) {
            if self.budget == 0 {
                return State::Waiting;
            }
            self.budget -= 1;
            let id = entry.id.clone();
            let dir = entry.dir(root);
            let key = format!("raw:{id}");
            // Cached by where the picture came from, so a changed source is
            // never shown from an old cache. A transcript's pages are for
            // printing: without its own cover it shows its collection's,
            // which is not cached for each item.
            let own_cache = self.dir.join(format!("{id}.cover.png"));
            let page_cache = self.dir.join(format!("{id}.page.png"));
            let own = entry.cover.as_ref().or(entry.pages.first().filter(|_| !entry.transcript));
            let pdf = entry.pdf.as_ref().filter(|_| !entry.transcript && renderer.error.is_none());
            let state = if let Some(file) = own {
                let (path, save) =
                    if own_cache.is_file() { (own_cache, None) } else { (dir.join(file), Some(own_cache)) };
                self.loader.send(Job::File { key, path, max: RAW, save });
                State::Waiting
            } else if pdf.is_some() && page_cache.is_file() {
                self.loader.send(Job::File { key, path: page_cache, max: RAW, save: None });
                State::Waiting
            } else if let Some(file) = pdf {
                let tag = self.next_tag;
                self.next_tag += 1;
                self.tags.insert(tag, id.clone());
                renderer.request(pdf::Request {
                    path: dir.join(file),
                    page: 1,
                    width: RAW.0,
                    height: RAW.1,
                    fit: Fit::Page,
                    tag,
                });
                State::Waiting
            } else if let Some(file) = &entry.shared_cover {
                self.loader.send(Job::File { key, path: dir.join(file), max: RAW, save: None });
                State::Waiting
            } else {
                State::None
            };
            self.raw.insert(id, Slot { state, used: self.frame });
        }
        let slot = self.raw.get_mut(&entry.id).expect("just inserted");
        slot.used = self.frame;
        match &slot.state {
            State::Waiting => State::Waiting,
            State::Ready(p) => State::Ready(p.clone()),
            State::None => State::None,
        }
    }

    /// A made texture by key, marked as used; `None` when not made yet.
    fn made(&mut self, key: &str) -> Option<Look> {
        let slot = self.made.get_mut(key)?;
        slot.used = self.frame;
        Some(match slot.state {
            State::Waiting => Look::Waiting,
            State::Ready(t) => Look::Picture(t),
            State::None => Look::Plain,
        })
    }

    fn draw_later(&mut self, key: String, task: impl FnOnce() -> Option<Pixels> + Send + 'static) -> Look {
        if self.tasks == 0 {
            return Look::Waiting;
        }
        self.tasks -= 1;
        let k = key.clone();
        self.loader.send(Job::Task(Box::new(move || vec![(k, task())])));
        self.made.insert(key, Slot { state: State::Waiting, used: self.frame });
        Look::Waiting
    }

    /// The entry's cover cropped to fill a `w`×`h` box with corner radius `r`.
    pub fn filled(&mut self, entry: &Entry, w: f32, h: f32, r: f32, root: &Path, renderer: &Renderer) -> Look {
        let key = format!("fill:{w}x{h}:{r}:{}", entry.id);
        if let Some(look) = self.made(&key) {
            return look;
        }
        match self.raw(entry, root, renderer) {
            State::Waiting => Look::Waiting,
            State::None => Look::Plain,
            State::Ready(p) => {
                let (w, h, r) = (self.px(w), self.px(h), r * self.scale);
                self.draw_later(key, move || Some(art::cover_card(&p, w, h, r, false)))
            }
        }
    }

    /// The entry's whole cover in its own shape, as large as fits in
    /// `w`×`h`.
    pub fn fitted(&mut self, entry: &Entry, w: f32, h: f32, root: &Path, renderer: &Renderer) -> Look {
        let key = format!("fit:{w}x{h}:{}", entry.id);
        if let Some(look) = self.made(&key) {
            return look;
        }
        match self.raw(entry, root, renderer) {
            State::Waiting => Look::Waiting,
            State::None => Look::Plain,
            State::Ready(p) => {
                let (w, h, r) = (self.px(w), self.px(h), BOOK_RADIUS * self.scale);
                self.draw_later(key, move || Some(art::cover_fit(&p, w, h, r)))
            }
        }
    }

    /// A texture's size in logical units.
    pub fn size(&self, tex: &Texture2D) -> (f32, f32) {
        (tex.width as f32 / self.scale, tex.height as f32 / self.scale)
    }

    /// The entry's shelf card: its whole cover, in its own shape.
    pub fn card(&mut self, entry: &Entry, root: &Path, renderer: &Renderer) -> Look {
        self.fitted(entry, CARD_W, CARD_H, root, renderer)
    }

    /// A folder's shelf picture: its own cover in its own shape when it has
    /// one, else a tinted card holding the covers of its first books in a grid.
    pub fn folder(
        &mut self,
        path: &str,
        own: Option<&FolderCover>,
        books: &[&Entry],
        tint: Color,
        root: &Path,
        renderer: &Renderer,
    ) -> Look {
        let (w, h, r) = (self.px(CARD_W), self.px(CARD_H), BOOK_RADIUS * self.scale);
        if let Some(own) = own {
            let key = format!("folder:{path}:{}", own.stamp());
            if let Some(look) = self.made(&key) {
                return look;
            }
            let file = path.split('/').fold(root.to_path_buf(), |p, part| p.join(part)).join(&own.file);
            return self.draw_later(key, move || {
                let cover = shelf::images::load(&file, (2 * w, 2 * h)).ok()?;
                Some(art::cover_fit(&cover, w, h, r))
            });
        }
        let mut covers = Vec::new();
        let mut ids = Vec::new();
        for book in books {
            if covers.len() == 4 {
                break;
            }
            match self.raw(book, root, renderer) {
                State::Waiting => return Look::Waiting,
                State::Ready(p) => {
                    covers.push(p);
                    ids.push(book.id.as_str());
                }
                State::None => {}
            }
        }
        if covers.is_empty() {
            return Look::Plain;
        }
        let key = format!("books:{path}:{}", ids.join(","));
        if let Some(look) = self.made(&key) {
            return look;
        }
        let card_r = CARD_RADIUS * self.scale;
        let bg = rgba(tint);
        self.draw_later(key, move || {
            let covers: Vec<Pixels> = covers.iter().map(|p| (**p).clone()).collect();
            Some(art::folder_fan_card(w, h, card_r, bg, &covers))
        })
    }

    /// A picture drawn once and kept.
    fn fixed(&mut self, key: String, make: impl FnOnce(&Covers) -> Pixels) -> Texture2D {
        if let Some(t) = self.fixed.get(&key) {
            return *t;
        }
        let p = make(self);
        let tex = gfx::texture_from_rgba(p.width, p.height, &p.rgba);
        self.fixed.insert(key, tex);
        tex
    }

    /// A card in an item's colour, for items without a cover.
    pub fn plain(&mut self, tint: Color) -> Texture2D {
        let key = format!("plain:{:02x}{:02x}{:02x}", tint.r, tint.g, tint.b);
        self.fixed(key, |s| art::folder_card(s.px(CARD_W), s.px(CARD_H), CARD_RADIUS * s.scale, muted(tint), &[]))
    }

    /// A home screen tile `size` across.
    pub fn tile(&mut self, icon: art::Icon, size: f32, top: u32, bottom: u32) -> Texture2D {
        self.fixed(format!("tile:{icon:?}"), |s| art::tile(icon, s.px(size), art::rgb(top), art::rgb(bottom)))
    }

    /// Number of cached fixed textures (for profiling).
    pub fn fixed_count(&self) -> usize {
        self.fixed.len()
    }

    /// Forgets every cover, after the library was rebuilt.
    pub fn clear(&mut self) {
        for (_, slot) in self.made.drain() {
            if let State::Ready(t) = slot.state {
                gfx::unload(t);
            }
        }
        self.raw.clear();
        self.tags.clear();
    }
}

/// The keys over `keep` that were used longest ago, sparing what this or
/// the last frame used and what is still being made.
fn stale<T>(slots: &HashMap<String, Slot<T>>, keep: usize, frame: u64) -> Vec<String> {
    if slots.len() <= keep {
        return Vec::new();
    }
    let mut old: Vec<(&String, u64)> = slots
        .iter()
        .filter(|(_, s)| s.used + 1 < frame && !matches!(s.state, State::Waiting))
        .map(|(k, s)| (k, s.used))
        .collect();
    old.sort_by_key(|&(_, used)| used);
    old.into_iter().take(slots.len() - keep).map(|(k, _)| k.clone()).collect()
}
