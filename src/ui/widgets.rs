//! Pieces several screens draw: the button hints, titles, focus rings and
//! shadows, progress bars, the toast, the volume bar, kind icons, sliding
//! lists and the option menu. Text is never smaller than 18 units, for
//! children reading at arm's length.
// Drawing takes a position, a size and colours.
#![allow(clippy::too_many_arguments)]

use super::app::Ctx;
use super::canvas::{self as cv, alpha, Canvas};
use super::covers::RING_PAD;
use super::input::Button;
use super::text::Face;
use raylib_sys::Color;
use shelf::anim::{ease_out_back, ease_out_cubic, lerp, Spring};
use shelf::library::Kind;

/// The middle of the row of button hints.
pub const HINT_Y: f32 = 446.0;
const KEY: Color = cv::rgb(0x3a3f4a);
const ON_KEY: Color = cv::rgb(0x14161b);

/// A button glyph centred on `cy` from `x`: a coloured circle for A, B, X
/// and Y, a key for the others, and arrows for `LR` and `UD`. Returns its width.
pub fn glyph(ctx: &Ctx, c: &Canvas, key: &str, x: f32, cy: f32, a: f32) -> f32 {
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
        c.text_center(&ctx.text, Face::Bold, key, x + r, cy + 0.5, 17.0, alpha(ON_KEY, a));
        return 2.0 * r;
    }
    let white = alpha(cv::rgb(0xeef1f5), a);
    match key {
        "LR" | "UD" => {
            let w = 46.0;
            c.fill(x, cy - r, w, 2.0 * r, 9.0, alpha(KEY, a));
            let (l, m) = (x + 15.0, x + 31.0);
            if key == "LR" {
                c.triangle((l - 5.0, cy), (l + 4.0, cy - 6.0), (l + 4.0, cy + 6.0), white);
                c.triangle((m + 5.0, cy), (m - 4.0, cy - 6.0), (m - 4.0, cy + 6.0), white);
            } else {
                c.triangle((l, cy - 6.0), (l - 6.0, cy + 4.0), (l + 6.0, cy + 4.0), white);
                c.triangle((m, cy + 6.0), (m - 6.0, cy - 4.0), (m + 6.0, cy - 4.0), white);
            }
            w
        }
        _ => {
            let w = ctx.text.measure(Face::Bold, key, 16.0).max(10.0) + 22.0;
            c.fill(x, cy - r, w, 2.0 * r, 9.0, alpha(KEY, a));
            c.text_center(&ctx.text, Face::Bold, key, x + w / 2.0, cy + 0.5, 16.0, white);
            w
        }
    }
}

/// The bottom row of button hints, drawn on the background; B, to go back,
/// always sits at the right.
pub fn hints(ctx: &Ctx, c: &Canvas, items: &[(&str, &str)]) {
    hints_faded(ctx, c, items, 1.0);
}

pub fn hints_faded(ctx: &Ctx, c: &Canvas, items: &[(&str, &str)], a: f32) {
    let cy = HINT_Y;
    let mut x = 24.0;
    for (key, label) in items.iter().filter(|(k, _)| *k != "B") {
        x += glyph(ctx, c, key, x, cy, a) + 10.0;
        x += c.text_mid(&ctx.text, Face::Body, label, x, cy, 20.0, alpha(cv::HINT, a)) + 26.0;
    }
    if let Some((key, label)) = items.iter().find(|(k, _)| *k == "B") {
        let left = c.text_right(&ctx.text, Face::Body, label, cv::W - 24.0, cy, 20.0, alpha(cv::HINT, a));
        glyph(ctx, c, key, left - 40.0, cy, a);
    }
}

/// A screen's title at the top left, with the rest of its path after it.
pub fn title(ctx: &mut Ctx, c: &Canvas, main: &str, rest: &str) {
    title_to(ctx, c, main, rest, cv::W - 24.0);
}

/// A screen's title, kept left of `right`.
pub fn title_to(ctx: &mut Ctx, c: &Canvas, main: &str, rest: &str, right: f32) {
    ctx.text.need(main);
    ctx.text.need(rest);
    let main = ctx.text.fit(Face::Title, main, 32.0, (right - 24.0).min(400.0));
    let w = c.text_mid(&ctx.text, Face::Title, &main, 24.0, 40.0, 32.0, cv::TEXT);
    if !rest.is_empty() {
        let room = right - (24.0 + w + 14.0);
        let rest = ctx.text.fit_start(Face::Body, rest, 20.0, room);
        c.text_mid(&ctx.text, Face::Body, &rest, 24.0 + w + 14.0, 42.0, 20.0, cv::SUB);
    }
}

/// A short message in the middle of an empty screen.
pub fn message(ctx: &mut Ctx, c: &Canvas, title: &str, hint: &str) {
    ctx.text.need(title);
    ctx.text.need(hint);
    let title = ctx.text.fit(Face::Bold, title, 26.0, 590.0);
    c.text_center(&ctx.text, Face::Bold, &title, cv::W / 2.0, 206.0, 26.0, cv::TEXT);
    let hint = ctx.text.fit(Face::Body, hint, 20.0, 590.0);
    c.text_center(&ctx.text, Face::Body, &hint, cv::W / 2.0, 248.0, 20.0, cv::SUB);
}

/// The white focus ring around a `w`×`h` box with corner radius `r`.
pub fn focus_ring(ctx: &mut Ctx, c: &Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
    let tex = ctx.covers.ring(w, h, r);
    let p = RING_PAD;
    c.texture(&tex, x - p, y - p, w + 2.0 * p, h + 2.0 * p, alpha(cv::WHITE, a));
}

/// A soft shadow under a `w`×`h` box, dropped `drop` units.
pub fn shadow(ctx: &mut Ctx, c: &Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, drop: f32, a: f32) {
    let (tex, pad) = ctx.covers.shadow(w, h, r);
    c.texture(&tex, x - pad, y - pad + drop, w + 2.0 * pad, h + 2.0 * pad, alpha(cv::WHITE, a));
}

pub fn bar(c: &Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, color: Color) {
    c.fill(x, y, w, h, h / 2.0, alpha(cv::WHITE, 0.16));
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        c.fill(x, y, (w * f).max(h), h, h / 2.0, color);
    }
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
    let w = (ctx.text.measure(Face::Body, s, 20.0) + 48.0).min(600.0);
    let x = (cv::W - w) / 2.0;
    let y = 372.0 + (1.0 - ease_out_cubic(a)) * 14.0;
    c.fill(x, y, w, 50.0, 25.0, alpha(cv::SURFACE_HI, 0.97 * a));
    let s = ctx.text.fit(Face::Body, s, 20.0, w - 48.0);
    c.text_center(&ctx.text, Face::Body, &s, cv::W / 2.0, y + 25.0, 20.0, alpha(cv::TEXT, a));
}

pub fn volume(ctx: &Ctx, c: &Canvas, level: f32, a: f32) {
    let (w, h) = (320.0, 56.0);
    let x = (cv::W - w) / 2.0;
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

pub fn folder_icon(c: &Canvas, cx: f32, cy: f32, s: f32, color: Color) {
    let (w, h) = (s * 0.86, s * 0.6);
    c.fill(cx - w / 2.0, cy - h / 2.0 - s * 0.08, w * 0.42, s * 0.2, s * 0.05, color);
    c.fill(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.08, color);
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

/// A round badge at (cx, cy) for an online download: a cloud while it is
/// not asked for, a ring filling up while it comes, `icon` drawn inside.
/// `state` is what [`shelf::online::Status::wanted`] says.
pub fn download_badge(c: &Canvas, cx: f32, cy: f32, r: f32, state: Option<Option<f32>>, time: f64, big: bool) {
    c.circle(cx, cy, r, alpha(cv::BLACK, 0.58));
    match state {
        None if big => download_icon(c, cx, cy, r * 1.15, cv::WHITE),
        None => cloud_icon(c, cx, cy, r * 1.25, cv::WHITE),
        Some(done) => {
            let w = (r * 0.16).max(3.0);
            c.ring(cx, cy, r - w, r, 0.0, 360.0, alpha(cv::WHITE, 0.22));
            match done {
                Some(f) => c.ring(cx, cy, r - w, r, -90.0, -90.0 + 360.0 * f.max(0.02), cv::ACCENT),
                None => {
                    // Waiting: a short arc going round.
                    let a = (time * 240.0 % 360.0) as f32;
                    c.ring(cx, cy, r - w, r, a, a + 70.0, cv::ACCENT_HI);
                }
            }
            download_icon(c, cx, cy, r * 0.95, cv::WHITE);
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
        List { focus: 0, rows, bar: Spring::new(0.0), scroll: Spring::new(0.0) }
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
        c.fill(0.0, 0.0, cv::W, cv::H, 0.0, alpha(cv::BLACK, 0.6 * e));
        let k = lerp(0.9, 1.0, ease_out_back(self.age / 0.3));
        let p = c.zoomed(k, cv::W / 2.0, cv::H / 2.0, 0.0);
        let h = MENU_ROW * self.items.len() as f32 + 28.0;
        let (x, w) = (90.0, 460.0);
        let y = (cv::H - h) / 2.0 - 18.0;
        shadow(ctx, &p, x, y, w, h, 26.0, 10.0, 0.6 * e);
        p.fill(x, y, w, h, 26.0, alpha(cv::SURFACE, e));
        let hy = y + 14.0 + self.bar.value * MENU_ROW;
        p.fill(x + 12.0, hy, w - 24.0, MENU_ROW - 6.0, 16.0, alpha(cv::SURFACE_HI, e));
        focus_ring(ctx, &p, x + 12.0, hy, w - 24.0, MENU_ROW - 6.0, 16.0, e);
        for (n, (key, value)) in self.items.iter().enumerate() {
            let cy = y + 14.0 + MENU_ROW * n as f32 + (MENU_ROW - 6.0) / 2.0;
            let focused = n == self.focus;
            p.text_mid(&ctx.text, Face::Body, shelf::i18n::t(key), x + 32.0, cy, 22.0, alpha(cv::TEXT, e));
            let color = alpha(if focused { cv::ACCENT_HI } else { cv::SUB }, e);
            let right = x + w - 32.0;
            let left = p.text_right(&ctx.text, Face::Bold, value, right - if focused { 20.0 } else { 0.0 }, cy, 22.0, color);
            if focused {
                arrows(&p, left - 22.0, right, cy, color);
            }
        }
        hints_faded(ctx, c, &[("A", shelf::i18n::t("choose")), ("B", shelf::i18n::t("back"))], e);
    }
}
