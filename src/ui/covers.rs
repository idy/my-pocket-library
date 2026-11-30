//! Cover pictures for the shelf: `cover.jpg` or `cover.png`, else the first
//! page. They are scaled once and cached as PNGs under `cache/covers` in the
//! save folder, which can be deleted at any time.

use super::gfx::{self, Job, Loader, Pixels};
use raylib_sys::Texture2D;
use shelf::index::Entry;
use shelf::pdf::{self, Fit, Renderer, Reply};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// PDF render tags for covers start here; lower tags are the reader's.
pub const TAG_BASE: u64 = 1 << 40;
const SIZE: (u32, u32) = (320, 240);

enum Slot {
    Waiting,
    Ready(Texture2D),
    None,
}

pub struct Covers {
    dir: PathBuf,
    slots: HashMap<String, Slot>,
    loader: Loader,
    tags: HashMap<u64, String>,
    next_tag: u64,
    /// Requests made this frame; a few per frame keep scrolling smooth.
    budget: usize,
}

impl Covers {
    pub fn new(save: &Path) -> Covers {
        Covers {
            dir: save.join("cache").join("covers"),
            slots: HashMap::new(),
            loader: Loader::start(),
            tags: HashMap::new(),
            next_tag: TAG_BASE,
            budget: 0,
        }
    }

    fn cached(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.png"))
    }

    /// Starts a frame: takes finished pictures and PDF replies.
    pub fn update(&mut self, replies: &mut Vec<Reply>) {
        self.budget = 3;
        for done in self.loader.done() {
            let slot = match done.pixels {
                Some(p) => Slot::Ready(gfx::texture_from_rgba(p.width, p.height, &p.rgba)),
                None => Slot::None,
            };
            if let Some(Slot::Ready(old)) = self.slots.insert(done.key, slot) {
                gfx::unload(old);
            }
        }
        replies.retain(|reply| {
            let (request, image) = match reply {
                Reply::Page { request, image } => (request, Some(image)),
                Reply::Failed { request, .. } => (request, None),
                Reply::Pages { .. } => return true,
            };
            let Some(id) = self.tags.remove(&request.tag) else { return true };
            let slot = match image {
                Some(img) => {
                    let pixels = Pixels { width: img.width, height: img.height, rgba: img.rgba.clone() };
                    let tex = gfx::texture_from_rgba(pixels.width, pixels.height, &pixels.rgba);
                    self.loader.send(Job::Save { path: self.cached(&id), pixels });
                    Slot::Ready(tex)
                }
                None => Slot::None,
            };
            self.slots.insert(id, slot);
            false
        });
    }

    /// The entry's cover, asking for it when it is not ready yet.
    pub fn get(&mut self, entry: &Entry, root: &Path, renderer: &Renderer) -> Option<&Texture2D> {
        if !self.slots.contains_key(&entry.id) {
            if self.budget == 0 {
                return None;
            }
            self.budget -= 1;
            let id = entry.id.clone();
            let dir = entry.dir(root);
            let cached = self.cached(&id);
            let job = if cached.is_file() {
                Some(Job::File { key: id.clone(), path: cached, max: SIZE, save: None })
            } else if let Some(file) = entry.cover.as_ref().or(entry.pages.first()) {
                Some(Job::File { key: id.clone(), path: dir.join(file), max: SIZE, save: Some(cached) })
            } else {
                None
            };
            match (job, &entry.pdf) {
                (Some(job), _) => {
                    self.loader.send(job);
                    self.slots.insert(id, Slot::Waiting);
                }
                (None, Some(file)) if renderer.error.is_none() => {
                    let tag = self.next_tag;
                    self.next_tag += 1;
                    self.tags.insert(tag, id.clone());
                    renderer.request(pdf::Request {
                        path: dir.join(file),
                        page: 1,
                        width: SIZE.0,
                        height: SIZE.1,
                        fit: Fit::Page,
                        tag,
                    });
                    self.slots.insert(id, Slot::Waiting);
                }
                _ => {
                    self.slots.insert(id, Slot::None);
                }
            }
        }
        match self.slots.get(&entry.id) {
            Some(Slot::Ready(t)) => Some(t),
            _ => None,
        }
    }

    /// Forgets every cover, after the library was rebuilt.
    pub fn clear(&mut self) {
        for (_, slot) in self.slots.drain() {
            if let Slot::Ready(t) = slot {
                gfx::unload(t);
            }
        }
        self.tags.clear();
    }
}
