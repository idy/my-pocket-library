//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center),
//! Copyright (c) 2026 gizlet, under the MIT License; see NOTICE.md.

use raylib_sys::{self as ffi, Color, Font, Vector2};
use rayui::platform::fonts::{Fonts, Weight};
use std::cell::RefCell;
use std::ffi::CString;

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Title,
    Body,
    Bold,
}

pub struct Text {
    fonts: RefCell<Fonts>,
    atlas_px: u32,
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

/// Large enough that the big text for children stays sharp.
const SIZE: f32 = 44.0;
/// Punctuation that stays with the character before it, and with the one after.
const CLOSING: &str = "，。、；：！？）」』》〉】”’…,.;:!?)]";
const OPENING: &str = "（「『《〈【“‘";
/// raylib sizes a font by its line height; sizes here are em sizes, as on
/// the web, which draw this much larger.
const EM: f32 = 1.22;

fn label(text: &str) -> CString {
    CString::new(text).unwrap_or_else(|_| CString::new(text.replace('\0', "�")).unwrap())
}

impl Text {
    pub fn new(scale: f32, labels: &str) -> Self {
        Self { fonts: RefCell::new(Fonts::new([labels, CLOSING, OPENING])), atlas_px: (SIZE * scale).round() as u32 }
    }

    pub fn resize(&mut self, scale: f32) {
        let pixels = (SIZE * scale).round() as u32;
        if self.atlas_px != pixels {
            self.fonts.get_mut().clear();
            self.atlas_px = pixels;
        }
    }

    pub fn midline(&self, face: Face, size: f32) -> f32 {
        size * EM * self.fonts.borrow().midline(face.weight())
    }

    pub fn need(&self, text: &str) {
        let mut fonts = self.fonts.borrow_mut();
        if fonts.ensure(text) {
            unsafe { ffi::rlDrawRenderBatchActive() };
            fonts.rebuild_if_needed();
        }
    }

    fn font(&self, face: Face, text: &str) -> Font {
        self.need(text);
        self.fonts.borrow_mut().face(face.weight(), self.atlas_px)
    }

    pub fn measure(&self, face: Face, s: &str, size: f32) -> f32 {
        unsafe { ffi::MeasureTextEx(self.font(face, s), label(s).as_ptr(), size * EM, 0.0).x }
    }

    /// Draws `s` with its top-left corner at the screen position `at`, `size`
    /// screen pixels high.
    pub fn draw(&self, face: Face, s: &str, at: Vector2, size: f32, color: Color) {
        unsafe { ffi::DrawTextEx(self.font(face, s), label(s).as_ptr(), at, size * EM, 0.0, color) };
    }

    /// `s` shortened with an ellipsis to fit `width`.
    pub fn fit(&self, face: Face, s: &str, size: f32, width: f32) -> String {
        if self.measure(face, s, size) <= width {
            return s.to_string();
        }
        let mut chars: Vec<char> = s.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>() + "…";
            if self.measure(face, &candidate, size) <= width {
                return candidate;
            }
        }
        "…".into()
    }

    /// `s` shortened from the start, for paths whose end matters most.
    pub fn fit_start(&self, face: Face, s: &str, size: f32, width: f32) -> String {
        if self.measure(face, s, size) <= width {
            return s.to_string();
        }
        let mut chars: Vec<char> = s.chars().collect();
        while !chars.is_empty() {
            chars.remove(0);
            let candidate = format!("…{}", chars.iter().collect::<String>());
            if self.measure(face, &candidate, size) <= width {
                return candidate;
            }
        }
        "…".into()
    }

    /// `s` broken into lines no wider than `width`: between words, and
    /// after any character of a run of Chinese.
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
