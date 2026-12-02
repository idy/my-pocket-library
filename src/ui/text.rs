//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center),
//! Copyright (c) 2026 gizlet, under the MIT License; see NOTICE.md.
//!
//! Text in the launcher's fonts: Space Grotesk for titles, Inter for the
//! rest, and Droid Sans Fallback for every character those lack (Chinese,
//! and whatever a folder on the user's card is called). Each glyph is drawn
//! from the first font that has it. The fallback's atlas holds only the
//! characters seen so far and is rebuilt when new ones appear.

use raylib_sys::{self as ffi, Color, Font, Vector2};
use std::collections::BTreeSet;
use std::ffi::CString;
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Title,
    Body,
    Bold,
}

pub struct Text {
    title: Font,
    body: Font,
    bold: Font,
    fallback: Font,
    fallback_path: CString,
    fallback_chars: BTreeSet<char>,
    /// The size the fonts were rasterized at, per logical unit of size.
    scale: f32,
    /// How much larger the fallback's glyphs are drawn, and how far they
    /// move down as a fraction of the size, so Chinese matches the Latin
    /// text beside it.
    fallback_scale: f32,
    fallback_drop: f32,
}

/// The ink of `c` in `font`: its top and height, as fractions of the size.
fn ink(font: &Font, c: char) -> Option<(f32, f32)> {
    if !has(font, c) {
        return None;
    }
    unsafe {
        let i = ffi::GetGlyphIndex(*font, c as i32) as usize;
        let g = *font.glyphs.add(i);
        let r = *font.recs.add(i);
        let base = font.baseSize.max(1) as f32;
        Some((g.offsetY as f32 / base, r.height / base))
    }
}

/// Large enough that the big text for children stays sharp.
const SIZE: f32 = 44.0;
/// Punctuation that stays with the character before it, and with the one after.
const CLOSING: &str = "，。、；：！？）」』》〉】”’…,.;:!?)]";
const OPENING: &str = "（「『《〈【“‘";
/// raylib sizes a font by its line height; sizes here are em sizes, as on
/// the web, which draw this much larger.
pub const EM: f32 = 1.22;

fn latin() -> Vec<i32> {
    let mut cps: Vec<i32> = (32..127).collect();
    cps.extend(160..256);
    cps.extend(['…', '·', '–', '—', '‘', '’', '“', '”', '•', '→', '←', '↑', '↓'].iter().map(|&c| c as i32));
    cps
}

unsafe fn load(path: &CString, size: i32, cps: &mut [i32]) -> Font {
    let font = ffi::LoadFontEx(path.as_ptr(), size, cps.as_mut_ptr(), cps.len() as i32);
    ffi::SetTextureFilter(font.texture, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32);
    font
}

fn has(font: &Font, c: char) -> bool {
    let i = unsafe { ffi::GetGlyphIndex(*font, c as i32) };
    i >= 0 && i < font.glyphCount && unsafe { (*font.glyphs.add(i as usize)).value } == c as i32
}

impl Text {
    /// Loads the fonts from `dir` for a screen `scale` times the logical size.
    pub fn load(dir: &Path, scale: f32, extra: &str) -> Text {
        let path = |name: &str| CString::new(dir.join(name).to_string_lossy().into_owned()).unwrap();
        let size = (SIZE * scale).round() as i32;
        let mut cps = latin();
        let (title, body, bold) = unsafe {
            (
                load(&path("SpaceGrotesk-Bold.ttf"), size, &mut cps),
                load(&path("Inter-Regular.ttf"), size, &mut cps),
                load(&path("Inter-SemiBold.ttf"), size, &mut cps),
            )
        };
        let mut text = Text {
            title,
            body,
            bold,
            fallback: Font {
                baseSize: 0,
                glyphCount: 0,
                glyphPadding: 0,
                texture: unsafe { std::mem::zeroed() },
                recs: std::ptr::null_mut(),
                glyphs: std::ptr::null_mut(),
            },
            fallback_path: path("DroidSansFallbackFull.ttf"),
            fallback_chars: BTreeSet::new(),
            scale,
            fallback_scale: 1.0,
            fallback_drop: 0.0,
        };
        text.need(extra);
        text
    }

    fn font(&self, face: Face) -> &Font {
        match face {
            Face::Title => &self.title,
            Face::Body => &self.body,
            Face::Bold => &self.bold,
        }
    }

    /// Makes sure every character of `s` can be drawn.
    pub fn need(&mut self, s: &str) {
        let missing: Vec<char> = s
            .chars()
            .filter(|&c| !c.is_control() && !self.fallback_chars.contains(&c) && !has(&self.body, c))
            .collect();
        if missing.is_empty() && self.fallback.glyphCount > 0 {
            return;
        }
        self.fallback_chars.extend(missing);
        self.fallback_chars.insert('?');
        self.fallback_chars.insert('中');
        let mut cps: Vec<i32> = self.fallback_chars.iter().map(|&c| c as i32).collect();
        unsafe {
            if self.fallback.glyphCount > 0 {
                ffi::UnloadFont(self.fallback);
            }
            self.fallback = load(&self.fallback_path, (SIZE * self.scale).round() as i32, &mut cps);
        }
        // Chinese ink is drawn about 1.32 times the height of Latin capitals,
        // as the system fonts of the design draw it, and centred on them.
        if let (Some((cap_top, cap)), Some((han_top, han))) = (ink(&self.body, 'H'), ink(&self.fallback, '中')) {
            if han > 0.0 && cap > 0.0 {
                let k = (cap * 1.32 / han).clamp(0.8, 1.6);
                self.fallback_scale = k;
                self.fallback_drop = (cap_top + cap / 2.0) - k * (han_top + han / 2.0);
            }
        }
    }

    /// The font that draws `c`, its code point there, and the size and
    /// drop the glyph is drawn with.
    fn glyph(&self, face: Face, c: char) -> (&Font, i32, f32, f32) {
        let primary = self.font(face);
        if has(primary, c) {
            return (primary, c as i32, 1.0, 0.0);
        }
        if face == Face::Title && has(&self.bold, c) {
            return (&self.bold, c as i32, 1.0, 0.0);
        }
        if has(&self.fallback, c) {
            return (&self.fallback, c as i32, self.fallback_scale, self.fallback_drop);
        }
        (&self.body, '?' as i32, 1.0, 0.0)
    }

    fn advance(font: &Font, cp: i32, size: f32) -> f32 {
        unsafe {
            let i = ffi::GetGlyphIndex(*font, cp) as usize;
            let g = *font.glyphs.add(i);
            let width = if g.advanceX > 0 { g.advanceX as f32 } else { (*font.recs.add(i)).width };
            width * size / font.baseSize as f32
        }
    }

    /// Width of `s` at `size` logical units, in logical units.
    pub fn measure(&self, face: Face, s: &str, size: f32) -> f32 {
        let size = size * EM;
        s.chars()
            .map(|c| {
                let (font, cp, k, _) = self.glyph(face, c);
                Self::advance(font, cp, size * k)
            })
            .sum()
    }

    /// Draws `s` with its top-left corner at the screen position `at`, `size`
    /// screen pixels high.
    pub fn draw(&self, face: Face, s: &str, at: Vector2, size: f32, color: Color) {
        let size = size * EM;
        let mut x = at.x;
        for c in s.chars() {
            let (font, cp, k, drop) = self.glyph(face, c);
            if c != ' ' {
                let y = at.y + drop * size;
                unsafe { ffi::DrawTextCodepoint(*font, cp, Vector2 { x, y }, size * k, color) };
                // The fallback has one weight; bold text draws it twice, a
                // little apart.
                if face != Face::Body && std::ptr::eq(font, &self.fallback) {
                    let bold = Vector2 { x: x + size * 0.028, y };
                    unsafe { ffi::DrawTextCodepoint(*font, cp, bold, size * k, color) };
                }
            }
            x += Self::advance(font, cp, size * k);
        }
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
