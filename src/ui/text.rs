//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center)
//! and rayui (https://github.com/gizlet/rayui), Copyright (c) 2026 gizlet,
//! under the MIT License; see NOTICE.md.

use super::profile;
use raylib_sys::{self as ffi, Color, Font, Vector2};
use rayui::platform::fonts::{Fonts, Weight};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_char;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Title,
    Body,
    Bold,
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

    fn get(&self, face: Face, size_q: u32, s: &str) -> Option<f32> {
        self.entries.get(&(face, size_q))?.get(s).copied()
    }

    fn insert(&mut self, face: Face, size_q: u32, s: &str, width: f32) {
        if self.count >= 2048 {
            self.clear();
        }
        self.entries.entry((face, size_q)).or_default().insert(s.to_string(), width);
        self.count += 1;
    }
}

pub struct Text {
    fonts: RefCell<Fonts>,
    atlas_px: u32,
    widths: RefCell<MeasureCache>,
    cstr: RefCell<Vec<u8>>,
}

impl Face {
    fn weight(self) -> Weight {
        match self {
            Self::Title => Weight::Display,
            Self::Body => Weight::Regular,
            Self::Bold => Weight::Bold,
        }
    }
}

/// Base raster size in logical units: crisp for 38pt subtitles and 32pt titles
/// while keeping CJK font atlases compact on handheld VRAM.
const SIZE: f32 = 38.0;
/// Punctuation that stays with the character before it, and with the one after.
const CLOSING: &str = "，。、；：！？）」』》〉】”’…,.;:!?)]";
const OPENING: &str = "（「『《〈【“‘";
/// raylib sizes a font by its line height; sizes here are em sizes, as on
/// the web, which draw this much larger.
const EM: f32 = 1.22;

fn quantize_px(px_scale: f32) -> u32 {
    let q = (px_scale.clamp(1.0, 2.5) * 10.0).round() / 10.0;
    (SIZE * q).round() as u32
}

impl Text {
    pub fn new(px_scale: f32, labels: &str) -> Self {
        Self {
            fonts: RefCell::new(Fonts::new([labels, CLOSING, OPENING])),
            atlas_px: quantize_px(px_scale),
            widths: RefCell::new(MeasureCache::new()),
            cstr: RefCell::new(Vec::with_capacity(128)),
        }
    }

    pub fn resize(&mut self, px_scale: f32) {
        let pixels = quantize_px(px_scale);
        if self.atlas_px != pixels {
            self.fonts.get_mut().clear();
            self.widths.get_mut().clear();
            self.atlas_px = pixels;
        }
    }

    pub fn midline(&self, face: Face, size: f32) -> f32 {
        size * EM * self.fonts.borrow().midline(face.weight())
    }

    pub fn need(&self, text: &str) {
        let mut fonts = self.fonts.borrow_mut();
        if fonts.ensure(text) {
            profile::note_flush();
            unsafe { ffi::rlDrawRenderBatchActive() };
            fonts.rebuild_if_needed();
            self.widths.borrow_mut().clear();
        }
    }

    fn font(&self, face: Face, text: &str) -> Font {
        self.need(text);
        self.fonts.borrow_mut().face(face.weight(), self.atlas_px)
    }

    fn with_cstr<R>(&self, text: &str, f: impl FnOnce(*const c_char) -> R) -> R {
        let mut buf = self.cstr.borrow_mut();
        buf.clear();
        if text.as_bytes().contains(&0) {
            for b in text.bytes() {
                if b == 0 {
                    buf.extend_from_slice("".as_bytes());
                } else {
                    buf.push(b);
                }
            }
        } else {
            buf.extend_from_slice(text.as_bytes());
        }
        buf.push(0);
        let ptr = buf.as_ptr().cast();
        f(ptr)
    }

    pub fn measure(&self, face: Face, s: &str, size: f32) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let size_q = (size * 10.0).round() as u32;
        if let Some(w) = self.widths.borrow().get(face, size_q, s) {
            return w;
        }
        let font = self.font(face, s);
        let w = self.with_cstr(s, |ptr| unsafe { ffi::MeasureTextEx(font, ptr, size * EM, 0.0).x });
        self.widths.borrow_mut().insert(face, size_q, s, w);
        w
    }

    /// Draws `s` with its top-left corner at the screen position `at`, `size`
    /// window points high.
    pub fn draw(&self, face: Face, s: &str, at: Vector2, size: f32, color: Color) {
        if s.is_empty() || color.a == 0 {
            return;
        }
        let font = self.font(face, s);
        self.with_cstr(s, |ptr| unsafe { ffi::DrawTextEx(font, ptr, at, size * EM, 0.0, color) });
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
