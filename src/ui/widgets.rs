//! Pieces several screens draw: the button hints, progress bars, the toast,
//! the volume bar, kind icons and the option menu.
// Drawing takes a position, a size and colours.
#![allow(clippy::too_many_arguments)]

use super::app::Ctx;
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::text::Face;
use raylib_sys::Color;
use shelf::library::Kind;

pub const HINT_Y: f32 = 452.0;

/// A round button glyph with its letter, centered on `cy`; returns its width.
pub fn glyph(ctx: &Ctx, c: &Canvas, letter: &str, x: f32, cy: f32) -> f32 {
    let color = match letter {
        "A" => cv::rgb(0x3ddc97),
        "B" => cv::rgb(0xff5d63),
        "X" => cv::rgb(0x34b6ff),
        "Y" => cv::rgb(0xffc83d),
        _ => cv::SURFACE_HI,
    };
    let r = 10.0;
    if letter.len() == 1 {
        c.circle(x + r, cy, r, color);
    } else {
        c.fill(x, cy - r, 30.0, 2.0 * r, r, color);
    }
    let w = if letter.len() == 1 { 2.0 * r } else { 30.0 };
    c.text_center(&ctx.text, Face::Bold, letter, x + w / 2.0, cy, 13.0, cv::ON_ACCENT);
    w
}

/// The bottom row of button hints.
pub fn hints(ctx: &Ctx, c: &Canvas, items: &[(&str, &str)]) {
    c.fill(0.0, HINT_Y, cv::W, cv::H - HINT_Y, 0.0, alpha(cv::BLACK, 0.35));
    let mut x = 16.0;
    let cy = HINT_Y + 14.0;
    for (letter, label) in items {
        x += glyph(ctx, c, letter, x, cy) + 6.0;
        x += c.text_mid(&ctx.text, Face::Body, label, x, cy, 14.0, cv::DIM) + 18.0;
    }
}

pub fn bar(c: &Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, color: Color) {
    c.fill(x, y, w, h, h / 2.0, alpha(cv::WHITE, 0.12));
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        c.fill(x, y, (w * f).max(h), h, h / 2.0, color);
    }
}

pub fn toast(ctx: &Ctx, c: &Canvas, s: &str) {
    let w = (ctx.text.measure(Face::Body, s, 16.0) + 36.0).min(600.0);
    let x = (cv::W - w) / 2.0;
    c.fill(x, 392.0, w, 40.0, 20.0, alpha(cv::SURFACE_HI, 0.96));
    let s = ctx.text.fit(Face::Body, s, 16.0, w - 36.0);
    c.text_center(&ctx.text, Face::Body, &s, cv::W / 2.0, 412.0, 16.0, cv::TEXT);
}

pub fn volume(ctx: &Ctx, c: &Canvas, level: f32) {
    let (x, y, w) = (cv::W / 2.0 - 130.0, 24.0, 260.0);
    c.fill(x, y, w, 44.0, 22.0, alpha(cv::SURFACE_HI, 0.96));
    c.text_mid(&ctx.text, Face::Body, shelf::i18n::t("volume"), x + 18.0, y + 22.0, 15.0, cv::DIM);
    bar(c, x + 80.0, y + 18.0, w - 130.0, 8.0, level, cv::ACCENT);
    c.text_right(
        &ctx.text,
        Face::Bold,
        &format!("{}", (level * 100.0).round()),
        x + w - 16.0,
        y + 22.0,
        15.0,
        cv::TEXT,
    );
}

/// A soft color for an item, the same each time.
pub fn tint(id: &str) -> Color {
    const COLORS: [u32; 8] = [0x5b8def, 0xef7b5b, 0x4fbf8f, 0xc77ddb, 0xe8b23a, 0x45b5c4, 0xe86a92, 0x8c9b3e];
    let n = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    cv::rgb(COLORS[(n % 8) as usize])
}

/// A simple picture of an item's kind, centered on (cx, cy), `s` across.
pub fn kind_icon(c: &Canvas, kind: Kind, cx: f32, cy: f32, s: f32, color: Color) {
    match kind {
        Kind::Book => {
            let (w, h) = (s * 0.42, s * 0.62);
            c.fill(cx - w - 1.5, cy - h / 2.0, w, h, s * 0.06, color);
            c.fill(cx + 1.5, cy - h / 2.0, w, h, s * 0.06, color);
        }
        Kind::Album => {
            let r = s * 0.16;
            c.circle(cx - s * 0.18, cy + s * 0.2, r, color);
            c.circle(cx + s * 0.26, cy + s * 0.12, r, color);
            c.line(cx - s * 0.18 + r - 1.0, cy + s * 0.2, cx - s * 0.18 + r - 1.0, cy - s * 0.32, s * 0.06, color);
            c.line(cx + s * 0.26 + r - 1.0, cy + s * 0.12, cx + s * 0.26 + r - 1.0, cy - s * 0.4, s * 0.06, color);
            c.line(cx - s * 0.18 + r - 1.0, cy - s * 0.32, cx + s * 0.26 + r - 1.0, cy - s * 0.4, s * 0.08, color);
        }
        Kind::Video => {
            let (w, h) = (s * 0.8, s * 0.56);
            c.fill(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.1, color);
            c.triangle(
                (cx - s * 0.1, cy - s * 0.14),
                (cx - s * 0.1, cy + s * 0.14),
                (cx + s * 0.16, cy),
                cv::BG_BOTTOM,
            );
        }
    }
}

pub fn folder_icon(c: &Canvas, cx: f32, cy: f32, s: f32, color: Color) {
    let (w, h) = (s * 0.86, s * 0.6);
    c.fill(cx - w / 2.0, cy - h / 2.0 - s * 0.08, w * 0.42, s * 0.2, s * 0.05, color);
    c.fill(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.08, color);
}

pub fn play_icon(c: &Canvas, cx: f32, cy: f32, s: f32, playing: bool, color: Color) {
    if playing {
        c.fill(cx - s * 0.32, cy - s * 0.4, s * 0.24, s * 0.8, s * 0.05, color);
        c.fill(cx + s * 0.08, cy - s * 0.4, s * 0.24, s * 0.8, s * 0.05, color);
    } else {
        c.triangle((cx - s * 0.3, cy - s * 0.42), (cx - s * 0.3, cy + s * 0.42), (cx + s * 0.4, cy), color);
    }
}

/// A menu of options over the screen: Up and Down pick, Left, Right and A
/// change, B or X close.
pub struct Menu {
    pub items: Vec<(&'static str, String)>,
    pub focus: usize,
}

pub enum MenuAction {
    None,
    Close,
    /// The option changed by -1 or +1 (A counts as +1).
    Change(&'static str, i32),
}

impl Menu {
    pub fn new(items: Vec<(&'static str, String)>) -> Menu {
        Menu { items, focus: 0 }
    }

    pub fn update(&mut self, ctx: &Ctx) -> MenuAction {
        let i = &ctx.input;
        if i.pressed(Button::B) || i.pressed(Button::X) {
            return MenuAction::Close;
        }
        if i.pressed(Button::Up) {
            self.focus = (self.focus + self.items.len() - 1) % self.items.len();
        }
        if i.pressed(Button::Down) {
            self.focus = (self.focus + 1) % self.items.len();
        }
        let key = self.items[self.focus].0;
        if i.pressed(Button::Left) {
            return MenuAction::Change(key, -1);
        }
        if i.pressed(Button::Right) || i.pressed(Button::A) {
            return MenuAction::Change(key, 1);
        }
        MenuAction::None
    }

    pub fn set(&mut self, key: &str, value: String) {
        if let Some(item) = self.items.iter_mut().find(|(k, _)| *k == key) {
            item.1 = value;
        }
    }

    pub fn draw(&self, ctx: &Ctx, c: &Canvas) {
        c.fill(0.0, 0.0, cv::W, cv::H, 0.0, alpha(cv::BLACK, 0.55));
        let row = 48.0;
        let h = row * self.items.len() as f32 + 24.0;
        let (x, w) = (150.0, 340.0);
        let y = (cv::H - h) / 2.0 - 10.0;
        c.fill(x, y, w, h, 18.0, cv::SURFACE);
        for (n, (key, value)) in self.items.iter().enumerate() {
            let ry = y + 12.0 + row * n as f32;
            let focused = n == self.focus;
            if focused {
                c.fill(x + 8.0, ry, w - 16.0, row - 4.0, 12.0, cv::SURFACE_HI);
                c.outline(x + 8.0, ry, w - 16.0, row - 4.0, 12.0, 2.0, cv::ACCENT);
            }
            let cy = ry + (row - 4.0) / 2.0;
            c.text_mid(&ctx.text, Face::Body, shelf::i18n::t(key), x + 24.0, cy, 17.0, cv::TEXT);
            let color = if focused { cv::ACCENT_HI } else { cv::DIM };
            let shown = if focused { format!("< {value} >") } else { value.clone() };
            c.text_right(&ctx.text, Face::Bold, &shown, x + w - 24.0, cy, 17.0, color);
        }
        hints(ctx, c, &[("A", shelf::i18n::t("choose")), ("B", shelf::i18n::t("back"))]);
    }
}
