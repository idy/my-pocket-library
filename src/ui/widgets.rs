//! Pieces several screens draw: the button hints, titles, focus rings and
//! shadows, progress bars, scrollbars, the toast, the volume bar, kind icons,
//! sliding lists and the option menu. Text is never smaller than 18 units, for
//! children reading at arm's length.
// Drawing takes a position, a size and colours.
#![allow(clippy::too_many_arguments)]

use super::app::Ctx;
use super::canvas::{self as cv, alpha, Canvas, RingSpec};
use super::covers::RING_PAD;
use super::input::Button;
use super::text::Face;
use raylib_sys::Color;
use shelf::anim::{ease_out_back, ease_out_cubic, lerp, Spring};
use shelf::library::Kind;

const KEY: Color = cv::rgb(0x3a3f4a);
const ON_KEY: Color = cv::rgb(0x14161b);

/// The vertical centre of the bottom row of button hints.
pub fn hint_y(c: &Canvas) -> f32 {
    c.h() - 34.0
}

fn glyph_width(ctx: &Ctx, key: &str) -> f32 {
    let r = 15.0;
    match key {
        "A" | "B" | "X" | "Y" => 2.0 * r,
        "LR" | "UD" => 46.0,
        _ => ctx.text.measure(Face::Bold, key, 16.0).max(10.0) + 22.0,
    }
}

/// Draws only the shape part of a button glyph (Pass 1 of batched hints).
fn glyph_shape(c: &Canvas, key: &str, x: f32, cy: f32, w: f32, a: f32) {
    let r = 15.0;
    let round = match key {
        "A" => Some(cv::rgb(0x3ddc97)),
        "B" => Some(cv::rgb(0xff6b70)),
        "X" => Some(cv::rgb(0x4cb8ff)),
        "Y" => Some(cv::rgb(0xffc83d)),
        _ => None,
    };
    if let Some(color) = round {
        c.circle(x + r, cy, r, alpha(color, a));
        return;
    }
    let white = alpha(cv::rgb(0xeef1f5), a);
    c.fill(x, cy - r, w, 2.0 * r, 9.0, alpha(KEY, a));
    if key == "LR" {
        let (l, m) = (x + 15.0, x + 31.0);
        c.triangle((l - 5.0, cy), (l + 4.0, cy - 6.0), (l + 4.0, cy + 6.0), white);
        c.triangle((m + 5.0, cy), (m - 4.0, cy - 6.0), (m - 4.0, cy + 6.0), white);
    } else if key == "UD" {
        let (l, m) = (x + 15.0, x + 31.0);
        c.triangle((l, cy - 6.0), (l - 6.0, cy + 4.0), (l + 6.0, cy + 4.0), white);
        c.triangle((m, cy + 6.0), (m - 6.0, cy - 4.0), (m + 6.0, cy - 4.0), white);
    }
}

/// Draws only the text label inside a button glyph (Pass 2 of batched hints).
fn glyph_text(ctx: &Ctx, c: &Canvas, key: &str, x: f32, cy: f32, w: f32, a: f32) {
    let r = 15.0;
    match key {
        "A" | "B" | "X" | "Y" => {
            c.text_center(&ctx.text, Face::Bold, key, x + r, cy + 0.5, 17.0, alpha(ON_KEY, a));
        }
        "LR" | "UD" => {}
        _ => {
            c.text_center(&ctx.text, Face::Bold, key, x + w / 2.0, cy + 0.5, 16.0, alpha(cv::rgb(0xeef1f5), a));
        }
    }
}

/// The bottom row of button hints, drawn in two batched passes (shapes, then
/// text); B, to go back, always sits at the right.
pub fn hints(ctx: &Ctx, c: &Canvas, items: &[(&str, &str)]) {
    hints_faded(ctx, c, items, 1.0);
}

pub fn hints_faded(ctx: &Ctx, c: &Canvas, items: &[(&str, &str)], a: f32) {
    if a <= 0.0 || items.is_empty() {
        return;
    }
    let cy = hint_y(c);
    let mut left_layout: Vec<(&str, &str, f32, f32, f32)> = Vec::with_capacity(items.len());
    let mut x = 24.0;
    for &(key, label) in items.iter().filter(|(k, _)| *k != "B") {
        let gw = glyph_width(ctx, key);
        let lw = ctx.text.measure(Face::Body, label, 20.0);
        left_layout.push((key, label, x, gw, x + gw + 10.0));
        x += gw + 10.0 + lw + 26.0;
    }
    let back = items.iter().find(|(k, _)| *k == "B").map(|&(key, label)| {
        let lw = ctx.text.measure(Face::Body, label, 20.0);
        let label_x = c.w() - 24.0 - lw;
        let gw = glyph_width(ctx, key);
        (key, label, label_x - gw - 10.0, gw, label_x)
    });

    // Pass 1: all button backgrounds and arrows in one ShapeAtlas batch.
    for &(key, _, gx, gw, _) in &left_layout {
        glyph_shape(c, key, gx, cy, gw, a);
    }
    if let Some((key, _, gx, gw, _)) = back {
        glyph_shape(c, key, gx, cy, gw, a);
    }

    // Pass 2a: all Face::Bold button glyphs in one font batch.
    for &(key, _, gx, gw, _) in &left_layout {
        glyph_text(ctx, c, key, gx, cy, gw, a);
    }
    if let Some((key, _, gx, gw, _)) = back {
        glyph_text(ctx, c, key, gx, cy, gw, a);
    }
    // Pass 2b: all Face::Body hint labels in one font batch.
    let label_col = alpha(cv::HINT, a);
    for &(_, label, _, _, lx) in &left_layout {
        c.text_mid(&ctx.text, Face::Body, label, lx, cy, 20.0, label_col);
    }
    if let Some((_, label, _, _, lx)) = back {
        c.text_mid(&ctx.text, Face::Body, label, lx, cy, 20.0, label_col);
    }
}

/// A screen's title at the top left, with the rest of its path after it.
pub fn title(ctx: &mut Ctx, c: &Canvas, main: &str, rest: &str) {
    title_to(ctx, c, main, rest, c.w() - 24.0);
}

/// A screen's title, kept left of `right`.
pub fn title_to(ctx: &mut Ctx, c: &Canvas, main: &str, rest: &str, right: f32) {
    let max_main = (right - 24.0).min(c.w() * 0.65);
    let main = ctx.text.fit(Face::Title, main, 32.0, max_main);
    let w = c.text_mid(&ctx.text, Face::Title, &main, 24.0, 40.0, 32.0, cv::TEXT);
    if !rest.is_empty() {
        let room = right - (24.0 + w + 14.0);
        if room > 24.0 {
            let rest = ctx.text.fit_start(Face::Body, rest, 20.0, room);
            c.text_mid(&ctx.text, Face::Body, &rest, 24.0 + w + 14.0, 42.0, 20.0, cv::SUB);
        }
    }
}

/// A short message in the middle of an empty screen.
pub fn message(ctx: &mut Ctx, c: &Canvas, title: &str, hint: &str) {
    let max_w = (c.w() - 50.0).min(640.0);
    let cy = c.h() * 0.45;
    let title = ctx.text.fit(Face::Bold, title, 26.0, max_w);
    c.text_center(&ctx.text, Face::Bold, &title, c.w() / 2.0, cy - 10.0, 26.0, cv::TEXT);
    if !hint.is_empty() {
        let hint = ctx.text.fit(Face::Body, hint, 20.0, max_w);
        c.text_center(&ctx.text, Face::Body, &hint, c.w() / 2.0, cy + 32.0, 20.0, cv::SUB);
    }
}

/// The crisp white SDF focus ring around a `w`×`h` box with corner radius `r`.
pub fn focus_ring(_ctx: &mut Ctx, c: &Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
    let p = RING_PAD;
    c.outline(x - p, y - p, w + 2.0 * p, h + 2.0 * p, r + p, 4.0, alpha(cv::WHITE, a));
}

/// A soft 9-slice drop shadow under a `w`×`h` box, dropped `drop` units.
pub fn shadow(_ctx: &mut Ctx, c: &Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, drop: f32, a: f32) {
    c.shadow(x, y, w, h, r, drop, a);
}

pub fn bar(c: &Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, color: Color) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    c.fill(x, y, w, h, h / 2.0, alpha(cv::WHITE, 0.16));
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        c.fill(x, y, (w * f).max(h).min(w), h, h / 2.0, color);
    }
}

/// A subtle vertical scrollbar thumb when `total > visible`.
pub fn scrollbar(c: &Canvas, x: f32, y: f32, h: f32, scroll: f32, visible: usize, total: usize, a: f32) {
    if total <= visible || visible == 0 || h <= 16.0 || a <= 0.0 {
        return;
    }
    let w = 4.0;
    c.fill(x, y, w, h, w / 2.0, alpha(cv::WHITE, 0.08 * a));
    let frac = (visible as f32 / total as f32).clamp(0.12, 1.0);
    let thumb_h = (h * frac).max(20.0);
    let max_scroll = (total - visible) as f32;
    let pos = if max_scroll > 0.0 { (scroll / max_scroll).clamp(0.0, 1.0) } else { 0.0 };
    let thumb_y = y + pos * (h - thumb_h);
    c.fill(x, thumb_y, w, thumb_h, w / 2.0, alpha(cv::SUB, 0.55 * a));
}

/// A green tick in a circle, for finished items.
pub fn check_badge(c: &Canvas, cx: f32, cy: f32, r: f32) {
    c.circle(cx, cy, r, cv::SUCCESS);
    let t = r * 0.2;
    c.line(cx - 0.42 * r, cy + 0.02 * r, cx - 0.1 * r, cy + 0.34 * r, t, ON_KEY);
    c.line(cx - 0.1 * r, cy + 0.34 * r, cx + 0.45 * r, cy - 0.3 * r, t, ON_KEY);
}

/// Small arrows either side of a value that Left and Right change.
pub fn arrows(c: &Canvas, left: f32, right: f32, cy: f32, color: Color) {
    c.triangle((left, cy), (left + 8.0, cy - 7.0), (left + 8.0, cy + 7.0), color);
    c.triangle((right, cy), (right - 8.0, cy - 7.0), (right - 8.0, cy + 7.0), color);
}

/// How visible a message shown until `until` for `life` seconds is now:
/// it fades in and out.
pub fn fade(time: f64, until: f64, life: f64) -> f32 {
    let left = ((until - time) / 0.3) as f32;
    let since = ((time - (until - life)) / 0.2) as f32;
    left.min(since).clamp(0.0, 1.0)
}

pub fn toast(ctx: &Ctx, c: &Canvas, s: &str, a: f32) {
    let max_w = (c.w() - 40.0).min(600.0);
    let w = (ctx.text.measure(Face::Body, s, 20.0) + 48.0).min(max_w);
    let x = (c.w() - w) / 2.0;
    let y = c.h() - 108.0 + (1.0 - ease_out_cubic(a)) * 14.0;
    c.fill(x, y, w, 50.0, 25.0, alpha(cv::SURFACE_HI, 0.97 * a));
    let s = ctx.text.fit(Face::Body, s, 20.0, w - 48.0);
    c.text_center(&ctx.text, Face::Body, &s, c.w() / 2.0, y + 25.0, 20.0, alpha(cv::TEXT, a));
}

pub fn volume(ctx: &Ctx, c: &Canvas, level: f32, a: f32) {
    let (w, h) = (320.0, 56.0);
    let x = (c.w() - w) / 2.0;
    let y = 20.0 - (1.0 - ease_out_cubic(a)) * 14.0;
    c.fill(x, y, w, h, h / 2.0, alpha(cv::SURFACE_HI, 0.97 * a));
    let label_w =
        c.text_mid(&ctx.text, Face::Body, shelf::i18n::t("volume"), x + 24.0, y + h / 2.0, 20.0, alpha(cv::SUB, a));
    let bx = x + 24.0 + label_w + 16.0;
    bar(c, bx, y + h / 2.0 - 5.0, x + w - 72.0 - bx, 10.0, level, alpha(cv::ACCENT, a));
    let n = format!("{}", (level * 100.0).round());
    c.text_right(&ctx.text, Face::Bold, &n, x + w - 24.0, y + h / 2.0, 20.0, alpha(cv::TEXT, a));
}

/// A soft colour for an item, the same each time.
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

/// A cloud, for something online not downloaded yet.
pub fn cloud_icon(c: &Canvas, cx: f32, cy: f32, s: f32, color: Color) {
    c.circle(cx - s * 0.2, cy + s * 0.06, s * 0.2, color);
    c.circle(cx + s * 0.04, cy - s * 0.08, s * 0.27, color);
    c.circle(cx + s * 0.25, cy + s * 0.08, s * 0.18, color);
    c.fill(cx - s * 0.2, cy + s * 0.04, s * 0.45, s * 0.22, 0.0, color);
}

/// An arrow down onto a line, for downloading.
pub fn download_icon(c: &Canvas, cx: f32, cy: f32, s: f32, color: Color) {
    let t = s * 0.1;
    c.line(cx, cy - s * 0.38, cx, cy + s * 0.12, t, color);
    c.line(cx - s * 0.22, cy - s * 0.1, cx, cy + s * 0.12, t, color);
    c.line(cx + s * 0.22, cy - s * 0.1, cx, cy + s * 0.12, t, color);
    c.line(cx - s * 0.3, cy + s * 0.36, cx + s * 0.3, cy + s * 0.36, t, color);
}

/// Draws only the ShapeAtlas primitives of a download badge (backing circle +
/// cloud/download icon), so many badges batch with row fills before rings draw.
pub fn download_badge_shapes(c: &Canvas, cx: f32, cy: f32, r: f32, state: Option<Option<f32>>, big: bool, a: f32) {
    if a <= 0.0 || r <= 0.0 {
        return;
    }
    c.circle(cx, cy, r, alpha(cv::BLACK, 0.58 * a));
    let white = alpha(cv::WHITE, a);
    match state {
        None if big => download_icon(c, cx, cy, r * 1.15, white),
        None => cloud_icon(c, cx, cy, r * 1.25, white),
        Some(_) => download_icon(c, cx, cy, r * 0.95, white),
    }
}

/// Appends the SDF progress/spinner rings for an active download badge so a
/// screen can draw every badge's rings in one batched [`Canvas::draw_rings`] pass.
pub fn download_badge_rings(
    rings: &mut Vec<RingSpec>,
    cx: f32,
    cy: f32,
    r: f32,
    state: Option<Option<f32>>,
    time: f64,
    a: f32,
) {
    let Some(done) = state else { return };
    if a <= 0.0 || r <= 0.0 {
        return;
    }
    let w = (r * 0.16).max(3.0);
    rings.push(RingSpec {
        cx,
        cy,
        inner: r - w,
        outer: r,
        start: 0.0,
        end: 360.0,
        color: alpha(cv::WHITE, 0.22 * a),
        round_caps: false,
    });
    match done {
        Some(f) => rings.push(RingSpec {
            cx,
            cy,
            inner: r - w,
            outer: r,
            start: -90.0,
            end: -90.0 + 360.0 * f.max(0.02),
            color: alpha(cv::ACCENT, a),
            round_caps: true,
        }),
        None => {
            let deg = (time * 240.0 % 360.0) as f32;
            rings.push(RingSpec {
                cx,
                cy,
                inner: r - w,
                outer: r,
                start: deg,
                end: deg + 70.0,
                color: alpha(cv::ACCENT_HI, a),
                round_caps: true,
            });
        }
    }
}

pub fn play_icon(c: &Canvas, cx: f32, cy: f32, s: f32, playing: bool, color: Color) {
    if playing {
        c.fill(cx - s * 0.32, cy - s * 0.4, s * 0.24, s * 0.8, s * 0.06, color);
        c.fill(cx + s * 0.08, cy - s * 0.4, s * 0.24, s * 0.8, s * 0.06, color);
    } else {
        c.triangle((cx - s * 0.3, cy - s * 0.42), (cx - s * 0.3, cy + s * 0.42), (cx + s * 0.4, cy), color);
    }
}

/// A list moved with Up and Down, whose highlight slides to the focused
/// row and which scrolls to keep it in view.
pub struct List {
    pub focus: usize,
    rows: usize,
    bar: Spring,
    scroll: Spring,
}

impl List {
    /// A list showing `rows` rows at a time.
    pub fn new(rows: usize) -> List {
        List { focus: 0, rows: rows.max(1), bar: Spring::new(0.0), scroll: Spring::new(0.0) }
    }

    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows.max(1);
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn scroll_pos(&self) -> f32 {
        self.scroll.value
    }

    /// Moves the focus with Up and Down among `n` rows; true when it moved.
    pub fn keys(&mut self, ctx: &Ctx, n: usize) -> bool {
        let before = self.focus;
        self.focus = self.focus.min(n.saturating_sub(1));
        if ctx.input.pressed(Button::Down) && self.focus + 1 < n {
            self.focus += 1;
        }
        if ctx.input.pressed(Button::Up) && self.focus > 0 {
            self.focus -= 1;
        }
        before != self.focus
    }

    /// Puts the focus on row `i` at once, with no slide.
    pub fn jump(&mut self, i: usize, n: usize) {
        self.focus = i;
        self.bar.snap(i as f32);
        self.scroll.snap(self.first_for(n) as f32);
    }

    fn first_for(&self, n: usize) -> usize {
        self.focus.saturating_sub(self.rows / 2).min(n.saturating_sub(self.rows))
    }

    pub fn step(&mut self, dt: f32, n: usize) {
        self.focus = self.focus.min(n.saturating_sub(1));
        self.bar.to(self.focus as f32);
        self.scroll.to(self.first_for(n) as f32);
        self.bar.step(dt);
        self.scroll.step(dt);
    }

    /// The rows to draw, partly visible ones included.
    pub fn visible(&self, n: usize) -> std::ops::Range<usize> {
        let first = self.scroll.value.floor().max(0.0) as usize;
        first.min(n)..(first + self.rows + 1).min(n)
    }

    /// The top of row `i`, for rows `row` high from `top`.
    pub fn y(&self, i: usize, top: f32, row: f32) -> f32 {
        top + (i as f32 - self.scroll.value) * row
    }

    /// The top of the sliding highlight.
    pub fn bar_y(&self, top: f32, row: f32) -> f32 {
        top + (self.bar.value - self.scroll.value) * row
    }
}

/// A menu of options over the screen: Up and Down pick, Left, Right and A
/// change, B or X close. It pops in and its highlight slides.
pub struct Menu {
    pub items: Vec<(&'static str, String)>,
    pub focus: usize,
    age: f32,
    bar: Spring,
}

pub enum MenuAction {
    None,
    Close,
    /// The option changed by -1 or +1 (A counts as +1).
    Change(&'static str, i32),
}

const MENU_ROW: f32 = 58.0;

impl Menu {
    pub fn new(items: Vec<(&'static str, String)>) -> Menu {
        Menu { items, focus: 0, age: 0.0, bar: Spring::new(0.0) }
    }

    pub fn update(&mut self, ctx: &Ctx) -> MenuAction {
        self.age += ctx.dt;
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
        self.bar.to(self.focus as f32);
        self.bar.step(ctx.dt);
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

    pub fn draw(&self, ctx: &mut Ctx, c: &Canvas) {
        let e = ease_out_cubic(self.age / 0.22);
        c.fill(0.0, 0.0, c.w(), c.h(), 0.0, alpha(cv::BLACK, 0.6 * e));
        let k = lerp(0.9, 1.0, ease_out_back(self.age / 0.3));
        let p = c.zoomed(k, c.w() / 2.0, c.h() / 2.0, 0.0);
        let h = MENU_ROW * self.items.len() as f32 + 28.0;
        let w = (c.w() - 120.0).clamp(420.0, 520.0);
        let x = (c.w() - w) / 2.0;
        let y = (c.h() - h) / 2.0 - 18.0;

        // Pass 1: shadow, panel, highlight bar, focused arrows.
        shadow(ctx, &p, x, y, w, h, 26.0, 10.0, 0.6 * e);
        p.fill(x, y, w, h, 26.0, alpha(cv::SURFACE, e));
        let hy = y + 14.0 + self.bar.value * MENU_ROW;
        p.fill(x + 12.0, hy, w - 24.0, MENU_ROW - 6.0, 16.0, alpha(cv::SURFACE_HI, e));
        let right = x + w - 32.0;
        if let Some((_, value)) = self.items.get(self.focus) {
            let cy = y + 14.0 + MENU_ROW * self.focus as f32 + (MENU_ROW - 6.0) / 2.0;
            let vw = ctx.text.measure(Face::Bold, value, 22.0);
            let left = (right - 20.0) - vw;
            arrows(&p, left - 22.0, right, cy, alpha(cv::ACCENT_HI, e));
        }

        // Pass 2: SDF focus ring.
        focus_ring(ctx, &p, x + 12.0, hy, w - 24.0, MENU_ROW - 6.0, 16.0, e);

        // Pass 3a: all menu keys (Face::Body) in one font batch.
        for (n, (key, _)) in self.items.iter().enumerate() {
            let cy = y + 14.0 + MENU_ROW * n as f32 + (MENU_ROW - 6.0) / 2.0;
            p.text_mid(&ctx.text, Face::Body, shelf::i18n::t(key), x + 32.0, cy, 22.0, alpha(cv::TEXT, e));
        }
        // Pass 3b: all menu values (Face::Bold) in one font batch.
        for (n, (_, value)) in self.items.iter().enumerate() {
            let cy = y + 14.0 + MENU_ROW * n as f32 + (MENU_ROW - 6.0) / 2.0;
            let focused = n == self.focus;
            let color = alpha(if focused { cv::ACCENT_HI } else { cv::SUB }, e);
            p.text_right(&ctx.text, Face::Bold, value, right - if focused { 20.0 } else { 0.0 }, cy, 22.0, color);
        }
        hints_faded(ctx, c, &[("A", shelf::i18n::t("choose")), ("B", shelf::i18n::t("back"))], e);
    }
}
