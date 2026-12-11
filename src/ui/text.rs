//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center)
//! and rayui (https://github.com/gizlet/rayui), Copyright (c) 2026 gizlet,
//! under the MIT License; see NOTICE.md.

use super::profile;
use raylib_sys::{self as ffi, Color, Vector2};
use rayui::platform::fonts::{bucket_px, Fonts, Weight};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Title,
    Body,
    Bold,
    /// Large timed captions / article prose in `Transcript`.
    Subtitle,
}

struct MeasureCache {
    entries: HashMap<(Face, u32), HashMap<String, f32>>,
    count: usize,
}

impl MeasureCache {
    fn new() -> Self {
        Self { entries: HashMap::new(), count: 0 }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.count = 0;
    }

    fn clear_bucket(&mut self, face: Face) {
        let mut removed = 0usize;
        self.entries.retain(|&(f, _), map| {
            if f == face {
                removed += map.len();
                false
            } else {
                true
            }
        });
        self.count = self.count.saturating_sub(removed);
    }

    fn get(&self, face: Face, size_q: u32, s: &str) -> Option<f32> {
        self.entries.get(&(face, size_q))?.get(s).copied()
    }

    fn insert(&mut self, face: Face, size_q: u32, s: &str, width: f32) {
        if self.count >= 4096 {
            self.clear();
        }
        self.entries.entry((face, size_q)).or_default().insert(s.to_string(), width);
        self.count += 1;
    }
}

/// O(1) codepoint -> glyph index table for a `(Weight, bucket)` atlas, rebuilt
/// only when that bucket's generation or glyph count changes.
struct GlyphLookup {
    generation: u64,
    glyph_count: usize,
    texture_id: u32,
    ascii: [u16; 128],
    extra: HashMap<i32, usize>,
    fallback: usize,
}

impl GlyphLookup {
    fn from_font(generation: u64, font: &ffi::Font) -> Self {
        let count = font.glyphCount.max(0) as usize;
        let mut fallback = 0usize;
        let mut extra = HashMap::new();
        let mut ascii = [u16::MAX; 128];
        if count > 0 && !font.glyphs.is_null() {
            let glyphs = unsafe { std::slice::from_raw_parts(font.glyphs, count) };
            for (idx, g) in glyphs.iter().enumerate() {
                if g.value == '?' as i32 {
                    fallback = idx;
                }
                if (0..128).contains(&g.value) {
                    ascii[g.value as usize] = idx as u16;
                } else {
                    extra.insert(g.value, idx);
                }
            }
            for slot in &mut ascii {
                if *slot == u16::MAX {
                    *slot = fallback as u16;
                }
            }
        }
        Self { generation, glyph_count: count, texture_id: font.texture.id, ascii, extra, fallback }
    }

    #[inline]
    fn matches(&self, generation: u64, font: &ffi::Font) -> bool {
        self.generation == generation
            && self.glyph_count == font.glyphCount.max(0) as usize
            && self.texture_id == font.texture.id
    }

    #[inline]
    fn lookup(&self, cp: i32) -> usize {
        if (0..128).contains(&cp) {
            self.ascii[cp as usize] as usize
        } else {
            self.extra.get(&cp).copied().unwrap_or(self.fallback)
        }
    }
}

pub struct Text {
    fonts: RefCell<Fonts>,
    body_px: u32,
    large_px: u32,
    widths: RefCell<MeasureCache>,
    lookups: RefCell<HashMap<(Weight, u32), GlyphLookup>>,
}

impl Face {
    fn weight(self) -> Weight {
        match self {
            Self::Title => Weight::Display,
            Self::Body | Self::Subtitle => Weight::Regular,
            Self::Bold => Weight::Bold,
        }
    }
}

/// Punctuation that stays with the character before it, and with the one after.
const CLOSING: &str = "，。、；：！？）」』》〉】”’…,.;:!?)]";
const OPENING: &str = "（「『《〈【“‘";
/// raylib sizes a font by its line height; sizes here are em sizes, as on
/// the web, which draw this much larger.
const EM: f32 = 1.22;

fn quantize_scale(px_scale: f32) -> f32 {
    (px_scale.clamp(1.0, 2.5) * 10.0).round() / 10.0
}

fn body_bucket(px_scale: f32) -> u32 {
    bucket_px((24.0 * quantize_scale(px_scale)).ceil() as u32).clamp(28, 38)
}

fn large_bucket(px_scale: f32) -> u32 {
    bucket_px((38.0 * quantize_scale(px_scale)).ceil() as u32)
}

impl Text {
    pub fn new(px_scale: f32, labels: &str, cache_dir: Option<&Path>) -> Self {
        let body_px = body_bucket(px_scale);
        let large_px = large_bucket(px_scale);
        let mut fonts = Fonts::new([labels, CLOSING, OPENING]);
        if let Some(dir) = cache_dir {
            fonts.set_cache_dir(dir);
        }
        fonts.set_body_seed_max_bucket(body_px);
        // Seed fixed UI labels into the large display bucket too so screen titles
        // never stall or show missing glyphs on first display.
        fonts.ensure_for(Weight::Display, large_px, labels);
        fonts.ensure_for(Weight::Display, large_px, CLOSING);
        fonts.ensure_for(Weight::Display, large_px, OPENING);
        Self {
            fonts: RefCell::new(fonts),
            body_px,
            large_px,
            widths: RefCell::new(MeasureCache::new()),
            lookups: RefCell::new(HashMap::new()),
        }
    }

    #[inline]
    fn bucket(&self, face: Face) -> u32 {
        match face {
            Face::Title | Face::Subtitle => self.large_px,
            Face::Body | Face::Bold => self.body_px,
        }
    }

    pub fn resize(&mut self, px_scale: f32) {
        let body = body_bucket(px_scale);
        let large = large_bucket(px_scale);
        if self.body_px != body || self.large_px != large {
            let fonts = self.fonts.get_mut();
            fonts.clear();
            fonts.set_body_seed_max_bucket(body);
            self.widths.get_mut().clear();
            self.lookups.get_mut().clear();
            self.body_px = body;
            self.large_px = large;
        }
    }

    pub fn midline(&self, face: Face, size: f32) -> f32 {
        size * EM * self.fonts.borrow().midline(face.weight())
    }

    /// Queues characters from `text` into `face`'s bucket without flushing or
    /// rebuilding immediately. Call [`Text::flush`] before `BeginDrawing()` to
    /// upload all newly queued glyphs in one incremental batch.
    pub fn queue(&self, face: Face, text: &str) {
        if text.is_empty() {
            return;
        }
        self.fonts.borrow_mut().ensure_for(face.weight(), self.bucket(face), text);
    }

    /// Queues `text` into both `Face::Body` and `Face::Bold` (shared body bucket).
    pub fn queue_body_and_bold(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut fonts = self.fonts.borrow_mut();
        fonts.ensure_for(Weight::Regular, self.body_px, text);
        fonts.ensure_for(Weight::Bold, self.body_px, text);
    }

    /// Incrementally uploads any glyphs queued via [`Text::queue`]. Must be
    /// called outside `BeginDrawing()` (e.g. right after `Screen::prepare`).
    pub fn flush(&self) {
        let mut fonts = self.fonts.borrow_mut();
        if fonts.has_pending() {
            let before = fonts.generation();
            if fonts.rebuild_if_needed() && fonts.generation() != before {
                self.widths.borrow_mut().clear();
            }
        }
    }

    /// Ensures `text` is present in `face`'s bucket immediately. On steady
    /// frames (when all glyphs were pre-queued in `prepare()`) this is an O(N)
    /// hash lookup with zero GPU work; if an unseen glyph arrives mid-frame, it
    /// flushes the active batch and incrementally appends only that bucket.
    fn ensure_face_now(&self, face: Face, text: &str) {
        if text.is_empty() {
            return;
        }
        let weight = face.weight();
        let px = self.bucket(face);
        let mut fonts = self.fonts.borrow_mut();
        if fonts.ensure_for(weight, px, text) {
            if unsafe { ffi::IsWindowReady() } {
                profile::note_flush();
                unsafe { ffi::rlDrawRenderBatchActive() };
            }
            let before = fonts.bucket_generation(weight, px);
            if fonts.rebuild_if_needed() && fonts.bucket_generation(weight, px) != before {
                self.widths.borrow_mut().clear_bucket(face);
            }
        }
    }

    /// Pre-seeds characters into the shared body seed (`Body` & `Bold`) without
    /// rebuilding mid-frame. Call [`Text::flush`] outside `BeginDrawing()` to
    /// upload queued glyphs; individual `measure`/`draw` calls also upload
    /// lazily if a glyph was not pre-queued.
    pub fn need(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.fonts.borrow_mut().ensure(text);
    }

    pub fn measure(&self, face: Face, s: &str, size: f32) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let size_q = (size * 10.0).round() as u32;
        if let Some(w) = self.widths.borrow().get(face, size_q, s) {
            return w;
        }
        self.ensure_face_now(face, s);
        let px = self.bucket(face);
        let w = self.fonts.borrow_mut().measure_text(face.weight(), px, s, size * EM);
        self.widths.borrow_mut().insert(face, size_q, s, w);
        w
    }

    /// Draws `s` with its top-left corner at the screen position `at`, `size`
    /// window points high, using O(1) glyph lookup in a single `RL_QUADS` batch.
    pub fn draw(&self, face: Face, s: &str, at: Vector2, size: f32, color: Color) {
        if s.is_empty() || color.a == 0 {
            return;
        }
        self.ensure_face_now(face, s);
        let weight = face.weight();
        let px = self.bucket(face);
        let (font, generation) = {
            let mut fonts = self.fonts.borrow_mut();
            let font = fonts.face(weight, px);
            let generation = fonts.bucket_generation(weight, px);
            (font, generation)
        };
        if font.texture.id == 0 || font.glyphCount <= 0 || font.glyphs.is_null() || font.recs.is_null() {
            return;
        }
        let mut lookups = self.lookups.borrow_mut();
        let key = (weight, px);
        let needs_rebuild = lookups.get(&key).is_none_or(|l| !l.matches(generation, &font));
        if needs_rebuild {
            lookups.insert(key, GlyphLookup::from_font(generation, &font));
        }
        let lookup = &lookups[&key];
        let count = font.glyphCount as usize;
        let glyphs = unsafe { std::slice::from_raw_parts(font.glyphs, count) };
        let recs = unsafe { std::slice::from_raw_parts(font.recs, count) };

        let font_size = size * EM;
        let scale_factor = font_size / font.baseSize.max(1) as f32;
        let pad = font.glyphPadding as f32;
        let inv_w = if font.texture.width > 0 { 1.0 / font.texture.width as f32 } else { 0.0 };
        let inv_h = if font.texture.height > 0 { 1.0 / font.texture.height as f32 } else { 0.0 };
        let line_step = font_size + 2.0;

        let mut offset_x = 0.0f32;
        let mut offset_y = 0.0f32;
        unsafe {
            ffi::rlSetTexture(font.texture.id);
            ffi::rlBegin(ffi::RL_QUADS as i32);
            ffi::rlNormal3f(0.0, 0.0, 1.0);
            ffi::rlColor4ub(color.r, color.g, color.b, color.a);
        }
        for c in s.chars() {
            if c == '\n' {
                offset_x = 0.0;
                offset_y += line_step;
                continue;
            }
            let idx = lookup.lookup(c as i32);
            let g = &glyphs[idx];
            let rec = recs[idx];
            if c != ' ' && c != '\t' && rec.width > 0.0 && rec.height > 0.0 {
                let x0 = at.x + offset_x + (g.offsetX as f32 - pad) * scale_factor;
                let y0 = at.y + offset_y + (g.offsetY as f32 - pad) * scale_factor;
                let x1 = x0 + (rec.width + 2.0 * pad) * scale_factor;
                let y1 = y0 + (rec.height + 2.0 * pad) * scale_factor;
                let u0 = (rec.x - pad) * inv_w;
                let v0 = (rec.y - pad) * inv_h;
                let u1 = (rec.x + rec.width + pad) * inv_w;
                let v1 = (rec.y + rec.height + pad) * inv_h;
                unsafe {
                    ffi::rlCheckRenderBatchLimit(4);
                    ffi::rlTexCoord2f(u0, v0);
                    ffi::rlVertex2f(x0, y0);
                    ffi::rlTexCoord2f(u0, v1);
                    ffi::rlVertex2f(x0, y1);
                    ffi::rlTexCoord2f(u1, v1);
                    ffi::rlVertex2f(x1, y1);
                    ffi::rlTexCoord2f(u1, v0);
                    ffi::rlVertex2f(x1, y0);
                }
            }
            if g.advanceX > 0 {
                offset_x += g.advanceX as f32 * scale_factor;
            } else {
                offset_x += rec.width * scale_factor;
            }
        }
        unsafe {
            ffi::rlEnd();
            ffi::rlSetTexture(0);
        }
    }

    /// `s` shortened with an ellipsis to fit `width` (binary search).
    pub fn fit(&self, face: Face, s: &str, size: f32, width: f32) -> String {
        if width <= 0.0 {
            return String::new();
        }
        if self.measure(face, s, size) <= width {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let candidate: String = chars[..mid].iter().collect::<String>() + "…";
            if self.measure(face, &candidate, size) <= width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 {
            "…".into()
        } else {
            chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
        }
    }

    /// `s` shortened from the start, for paths whose end matters most.
    pub fn fit_start(&self, face: Face, s: &str, size: f32, width: f32) -> String {
        if width <= 0.0 {
            return String::new();
        }
        if self.measure(face, s, size) <= width {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let n = chars.len();
        let (mut lo, mut hi) = (0usize, n);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let candidate = format!("…{}", chars[n - mid..].iter().collect::<String>());
            if self.measure(face, &candidate, size) <= width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 {
            "…".into()
        } else {
            format!("…{}", chars[n - lo..].iter().collect::<String>())
        }
    }

    /// `s` broken into lines no wider than `width`: between words, and
    /// between Chinese characters, but never with closing punctuation at the
    /// start of a line or opening punctuation at the end of one.
    pub fn wrap(&self, face: Face, s: &str, size: f32, width: f32) -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        let mut word = String::new();
        for c in s.chars() {
            if c.is_whitespace() {
                if !word.is_empty() && !word.ends_with(' ') {
                    words.push(std::mem::take(&mut word));
                }
                if word.is_empty() {
                    word.push(' ');
                }
            } else if CLOSING.contains(c) && word.is_empty() && !words.is_empty() {
                words.last_mut().unwrap().push(c);
            } else if OPENING.contains(c) {
                word.push(c);
            } else if c as u32 >= 0x2e80 {
                word.push(c);
                words.push(std::mem::take(&mut word));
            } else {
                word.push(c);
            }
        }
        if !word.trim().is_empty() {
            words.push(word);
        }
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in words {
            let joined = format!("{line}{word}");
            if !line.trim().is_empty() && self.measure(face, joined.trim(), size) > width {
                lines.push(line.trim().to_string());
                line = word.trim_start().to_string();
            } else {
                line = joined;
            }
        }
        if !line.trim().is_empty() {
            lines.push(line.trim().to_string());
        }
        lines
    }
}
