//! Reading a talk or a long story as text instead of its printable PDF: its
//! subtitles, with the line being spoken bright and kept near the top, or
//! else its article, scrolled along as the audio plays. The item's tracks
//! play in order as one recording, which the subtitle times count through.
//! Left and Right go to the previous and next line, L and R to the previous
//! and next track; repeat plays the line again and again.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::playback::{self, speed_label, SPEEDS};
use super::session::Session;
use super::text::Face;
use super::widgets::{self, Menu, MenuAction};
use shelf::anim::{lerp, Spring};
use shelf::gst::Player;
use shelf::i18n::{clock, t};
use shelf::index::Entry;
use shelf::power::Hold;
use shelf::progress::{Mode, Position};
use shelf::srt::{self, Cue};
use std::path::PathBuf;

/// The line being spoken is drawn this large; the lines around it shrink
/// toward `SMALL` of it as they move away, like under a magnifier, keeping
/// their line breaks.
const BIG: f32 = 38.0;
const BIG_LINE: f32 = 50.0;
const SMALL: f32 = 0.58;
/// The article's text.
const SIZE: f32 = 30.0;
const LINE: f32 = 40.0;
const GAP: f32 = 20.0;
const TOP: f32 = 64.0;
/// Where the top of the line being spoken is kept.
const FOCUS_Y: f32 = 136.0;
const SCROLL_STEP: f32 = 120.0;
/// Lines fade out over this distance from the top and bottom of the text.
const FADE: f32 = 36.0;

/// How visible a line centred at `cy` is, fading near the edges.
fn edge(cy: f32, bottom: f32) -> f32 {
    ((cy - (TOP + 8.0)) / FADE).min(((bottom - 12.0) - cy) / FADE).clamp(0.0, 1.0)
}

fn column(c: &Canvas) -> (f32, f32, f32) {
    let width = (c.w() - 88.0).min(760.0).max(320.0);
    let left = (c.w() - width) / 2.0;
    let bottom = (c.h() - 94.0).max(TOP + 120.0);
    (left, width, bottom)
}
/// After scrolling by hand, the article follows the audio again this much later.
const MANUAL: f32 = 6.0;

struct Block {
    lines: Vec<String>,
    y: f32,
    h: f32,
}

pub struct Transcript {
    entry: Entry,
    session: Session,
    paths: Vec<Option<PathBuf>>,
    /// Each track's length, from its header or once it has played.
    lengths: Vec<Option<f64>>,
    cues: Vec<Cue>,
    /// The article's paragraphs, when there are no subtitles.
    paragraphs: Vec<String>,
    blocks: Vec<Block>,
    layout_width: f32,
    height: f32,
    track: usize,
    player: Option<Player>,
    applied_volume: f64,
    rate: f64,
    repeat: bool,
    /// The line played again and again while repeat is on.
    looping: Option<usize>,
    menu: Option<Menu>,
    scroll: Spring,
    /// The line in the middle of the magnifier, moving smoothly between lines.
    focus: Spring,
    placed: bool,
    manual: f32,
}

fn read(path: Option<PathBuf>) -> Option<String> {
    std::fs::read(path?).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

impl Transcript {
    pub fn open(ctx: &mut Ctx, entry: &Entry) -> Option<Transcript> {
        let cues = entry
            .subtitles
            .as_ref()
            .and_then(|f| read(ctx.entry_path(entry, f)))
            .map(|s| srt::parse(&s))
            .unwrap_or_default();
        let paragraphs: Vec<String> = if cues.is_empty() {
            let text = entry.article.as_ref().and_then(|f| read(ctx.entry_path(entry, f))).unwrap_or_default();
            text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
        } else {
            Vec::new()
        };
        if cues.is_empty() && paragraphs.is_empty() {
            ctx.toast(t("cannot_open"));
            return None;
        }
        let paths: Vec<Option<PathBuf>> = entry.tracks.iter().map(|tr| ctx.entry_path(entry, &tr.file)).collect();
        let lengths = paths
            .iter()
            .map(|p| {
                p.as_ref()
                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3")))
                    .and_then(|p| shelf::mp3::duration(p))
            })
            .collect();
        let session = Session::open(ctx, entry, Mode::Read);
        let pos = session.pos.clone();
        let at = pos
            .track
            .as_ref()
            .and_then(|id| entry.tracks.iter().position(|tr| entry.file_id(&tr.file) == Some(id.as_str())));
        let mut r = Transcript {
            entry: entry.clone(),
            session,
            paths,
            lengths,
            cues,
            paragraphs,
            blocks: Vec::new(),
            layout_width: 0.0,
            height: 0.0,
            track: at.unwrap_or(0),
            player: None,
            applied_volume: -1.0,
            rate: 1.0,
            repeat: false,
            looping: None,
            menu: None,
            scroll: Spring::new(0.0),
            focus: Spring::new(0.0),
            placed: false,
            manual: 0.0,
        };
        if !r.entry.tracks.is_empty() {
            if let Err(e) = shelf::gst::available() {
                ctx.toast(format!("{} ({e})", t("no_player")));
            } else {
                let sec = if at.is_some() { pos.sec.unwrap_or(0.0) } else { 0.0 };
                r.start(ctx, r.track, sec, true);
            }
        }
        Some(r)
    }

    fn start(&mut self, ctx: &mut Ctx, index: usize, at: f64, play: bool) {
        self.player = None;
        self.applied_volume = -1.0;
        self.track = index;
        let Some(path) = self.paths.get(index).cloned().flatten() else { return };
        match Player::open(&path, false, at.max(0.0), play) {
            Ok(mut p) => {
                p.set_rate(self.rate);
                self.player = Some(p);
            }
            Err(e) => ctx.toast(format!("{}: {e}", t("no_player"))),
        }
    }

    /// Where track `index` starts in the recording.
    fn offset(&self, index: usize) -> f64 {
        self.lengths[..index.min(self.lengths.len())].iter().map(|l| l.unwrap_or(0.0)).sum()
    }

    fn total(&self) -> f64 {
        self.offset(self.lengths.len())
    }

    /// The time in the whole recording.
    fn now(&self) -> f64 {
        self.offset(self.track) + self.player.as_ref().map_or(0.0, |p| p.position())
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing() && !p.ended())
    }

    fn line(&self) -> Option<usize> {
        srt::at(&self.cues, self.now())
    }

    /// Plays from `sec` in the whole recording.
    fn seek(&mut self, ctx: &mut Ctx, sec: f64) {
        let sec = sec.max(0.0);
        let n = self.entry.tracks.len();
        if n == 0 {
            return;
        }
        let index = (0..n).rev().find(|&i| self.offset(i) <= sec + 1e-6).unwrap_or(0);
        let within = sec - self.offset(index);
        match &mut self.player {
            Some(p) if index == self.track => {
                p.seek(within);
                p.set_playing(true);
            }
            _ => self.start(ctx, index, within, true),
        }
    }

    fn step_line(&mut self, ctx: &mut Ctx, step: i32) {
        if self.cues.is_empty() {
            let at = self.now() + step as f64 * 10.0;
            self.seek(ctx, at);
            return;
        }
        let now = self.now();
        let current = srt::at(&self.cues, now);
        let target = match (current, step) {
            (None, _) => 0,
            (Some(c), s) if s < 0 && now - self.cues[c].start > 1.5 => c,
            (Some(c), s) => (c as i32 + s).clamp(0, self.cues.len() as i32 - 1) as usize,
        };
        if self.looping.is_some() {
            self.looping = Some(target);
        }
        self.seek(ctx, self.cues[target].start);
    }

    fn toggle(&mut self, ctx: &mut Ctx) {
        match &mut self.player {
            Some(p) => {
                let play = !p.playing() || p.ended();
                if p.ended() {
                    p.seek(0.0);
                }
                p.set_playing(play);
            }
            None if !self.entry.tracks.is_empty() => self.start(ctx, self.track, 0.0, true),
            None => ctx.toast(t("no_audio")),
        }
    }

    fn follow_player(&mut self, ctx: &mut Ctx) {
        let Some(p) = &mut self.player else { return };
        p.update();
        if (ctx.player_volume - self.applied_volume).abs() > 1e-3 {
            p.set_volume(ctx.player_volume);
            self.applied_volume = ctx.player_volume;
        }
        if self.lengths[self.track].is_none() {
            self.lengths[self.track] = p.duration();
        }
        if let Some(e) = p.error().map(str::to_string) {
            ctx.toast(format!("{}: {e}", t("cannot_open")));
            self.player = None;
            return;
        }
        if let Some(c) = self.looping {
            let end = self.cues.get(c + 1).map_or(self.cues[c].end, |next| next.start);
            let now = self.now();
            if now >= end || now < self.cues[c].start - 0.5 {
                self.seek(ctx, self.cues[c].start);
                return;
            }
        }
        let Some(p) = &mut self.player else { return };
        if !p.ended() {
            return;
        }
        if self.repeat && self.cues.is_empty() {
            p.seek(0.0);
            return;
        }
        p.set_playing(false);
        if self.track + 1 < self.entry.tracks.len() {
            self.start(ctx, self.track + 1, 0.0, true);
        } else {
            self.session.finish(ctx);
        }
    }

    fn menu_items(&self) -> Vec<(&'static str, String)> {
        vec![("speed", speed_label(self.rate)), ("repeat", t(if self.repeat { "on" } else { "off" }).into())]
    }

    fn change(&mut self, key: &str, step: i32) {
        match key {
            "speed" => {
                let i = SPEEDS.iter().position(|&s| s == self.rate).unwrap_or(0) as i32;
                self.rate = SPEEDS[(i + step).rem_euclid(SPEEDS.len() as i32) as usize];
                if let Some(p) = &mut self.player {
                    p.set_rate(self.rate);
                }
            }
            "repeat" => {
                self.repeat = !self.repeat;
                self.looping = if self.repeat { self.line() } else { None };
            }
            _ => {}
        }
        let items = self.menu_items();
        if let Some(menu) = &mut self.menu {
            for (k, v) in items {
                menu.set(k, v);
            }
        }
    }

    /// Wraps the text whenever the content column width changes.
    fn lay_out(&mut self, ctx: &mut Ctx, width: f32) {
        if !self.blocks.is_empty() && (self.layout_width - width).abs() < 2.0 {
            return;
        }
        self.blocks.clear();
        self.layout_width = width;
        let texts: Vec<&String> = if self.cues.is_empty() {
            self.paragraphs.iter().collect()
        } else {
            self.cues.iter().map(|c| &c.text).collect()
        };
        for text in &texts {
            ctx.text.queue(Face::Subtitle, text);
        }
        ctx.text.flush();
        let mut y = 0.0;
        let size = if self.cues.is_empty() { SIZE } else { BIG };
        for text in texts {
            let lines = ctx.text.wrap(Face::Subtitle, text, size, width);
            let h = lines.len() as f32 * LINE;
            self.blocks.push(Block { lines, y, h });
            y += h + GAP;
        }
        self.height = (y - GAP).max(0.0);
    }

    fn scroll_target(&self, bottom: f32) -> f32 {
        let view = bottom - TOP;
        let max = (self.height - view * 0.5).max(0.0);
        if !self.cues.is_empty() {
            return 0.0;
        }
        let total = self.total();
        if total <= 0.0 {
            return self.scroll.target;
        }
        let frac = (self.now() / total).clamp(0.0, 1.0) as f32;
        (frac * self.height - view * 0.35).clamp(0.0, max)
    }
}

impl Screen for Transcript {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        self.follow_player(ctx);
        if let Some(menu) = &mut self.menu {
            match menu.update(ctx) {
                MenuAction::Close => self.menu = None,
                MenuAction::Change(key, step) => self.change(key, step),
                MenuAction::None => {}
            }
        } else {
            let i = &ctx.input;
            if i.pressed(Button::B) {
                return Nav::Pop;
            }
            if i.pressed(Button::Y) {
                self.player = None;
                self.session.write(ctx);
                return match playback::Playback::open(ctx, &self.entry) {
                    Some(p) => Nav::Push(Box::new(p)),
                    None => Nav::Stay,
                };
            }
            let (left, right, up, down) =
                (i.pressed(Button::Left), i.pressed(Button::Right), i.pressed(Button::Up), i.pressed(Button::Down));
            if i.pressed(Button::A) {
                self.toggle(ctx);
            }
            let (_, _, bottom) = column(&Canvas::now());
            if self.cues.is_empty() && (up || down) {
                let step = if down { SCROLL_STEP } else { -SCROLL_STEP };
                let max = (self.height - (bottom - TOP) * 0.5).max(0.0);
                self.scroll.to((self.scroll.target + step).clamp(0.0, max));
                self.manual = MANUAL;
            } else if left || up {
                self.step_line(ctx, -1);
            } else if right || down {
                self.step_line(ctx, 1);
            }
            let shoulder = if ctx.input.pressed(Button::R) {
                1
            } else if ctx.input.pressed(Button::L) {
                -1
            } else {
                0
            };
            if shoulder != 0 && !self.entry.tracks.is_empty() {
                let next = (self.track as i32 + shoulder).clamp(0, self.entry.tracks.len() as i32 - 1) as usize;
                self.looping = None;
                self.repeat = false;
                self.start(ctx, next, 0.0, true);
            }
            if ctx.input.pressed(Button::X) {
                self.menu = Some(Menu::new(self.menu_items()));
            }
        }
        self.manual = (self.manual - ctx.dt).max(0.0);
        let (_, _, bottom) = column(&Canvas::now());
        if self.manual <= 0.0 && !self.blocks.is_empty() {
            let target = self.scroll_target(bottom);
            self.scroll.to(target);
        }
        self.scroll.step(ctx.dt);
        if !self.cues.is_empty() {
            let target = self.line().unwrap_or(0) as f32;
            if !self.placed {
                self.focus.snap(target);
                self.placed = true;
            }
            self.focus.to(target);
            self.focus.step(ctx.dt);
        }
        let track = self.entry.tracks.get(self.track);
        let track_id = track.and_then(|tr| self.entry.file_id(&tr.file)).map(str::to_string);
        let sec = self.player.as_ref().map(|p| p.position());
        self.session.pos = Position { page: track.and_then(|tr| tr.page), track: track_id, sec };
        let total = self.total();
        if total > 0.0 {
            self.session.total = Some(total);
            self.session.pct = (self.now() / total).clamp(0.0, 1.0);
        }
        let playing = self.playing();
        self.session.tick(ctx, playing);
        Nav::Stay
    }

    fn prepare(&mut self, ctx: &mut Ctx, c: &Canvas) {
        ctx.text.queue(Face::Bold, &self.entry.title);
        let (_, col_width, _) = column(c);
        self.lay_out(ctx, col_width);
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let (col_left, col_width, bottom) = column(c);
        self.lay_out(ctx, col_width);
        let total = self.total();
        let time = if total > 0.0 { format!("{} / {}", clock(self.now()), clock(total)) } else { String::new() };
        let left = c.text_right(&ctx.text, Face::Body, &time, c.w() - 24.0, 32.0, 20.0, cv::ACCENT_HI);
        let title = ctx.text.fit(Face::Bold, &self.entry.title, 24.0, left - 24.0 - 24.0);
        c.text_mid(&ctx.text, Face::Bold, &title, 24.0, 32.0, 24.0, cv::TEXT);
        c.clip(0.0, TOP, c.w(), bottom - TOP);
        if self.cues.is_empty() {
            for block in &self.blocks {
                let y = TOP + 8.0 + block.y - self.scroll.value;
                if y + block.h < TOP || y > bottom {
                    continue;
                }
                for (k, line) in block.lines.iter().enumerate() {
                    let cy = y + LINE * (k as f32 + 0.5);
                    c.text_mid(&ctx.text, Face::Subtitle, line, col_left, cy, SIZE, alpha(cv::HINT, edge(cy, bottom)));
                }
            }
        } else if !self.blocks.is_empty() {
            let n = self.blocks.len();
            let current = self.line();
            let f = self.focus.value.clamp(0.0, (n - 1) as f32);
            let near = |i: usize| (1.0 - (i as f32 - f).abs()).max(0.0);
            let scale = |i: usize| lerp(SMALL, 1.0, near(i));
            let step = |i: usize, b: &Block| (b.lines.len() as f32 * BIG_LINE + GAP) * scale(i);
            let mut ys = Vec::with_capacity(n);
            let mut y = 0.0;
            for (i, b) in self.blocks.iter().enumerate() {
                ys.push(y);
                y += step(i, b);
            }
            let i0 = (f.floor() as usize).min(n - 1);
            let at = ys[i0] + (f - i0 as f32) * step(i0, &self.blocks[i0]);
            let focus_y = (TOP + (bottom - TOP) * 0.22).max(FOCUS_Y);
            // Draw the active accent bar first so text lines batch cleanly.
            if let Some(i) = current.filter(|&i| i < n) {
                let k = scale(i);
                let top = focus_y + ys[i] - at;
                let h = self.blocks[i].lines.len() as f32 * BIG_LINE * k;
                if top + h >= TOP && top <= bottom {
                    c.fill(col_left - 20.0, top + 6.0 * k, 5.0, h - 12.0 * k, 2.5, cv::ACCENT);
                }
            }
            for (i, b) in self.blocks.iter().enumerate() {
                let k = scale(i);
                let top = focus_y + ys[i] - at;
                let h = b.lines.len() as f32 * BIG_LINE * k;
                if top + h < TOP || top > bottom {
                    continue;
                }
                let lit = if current == Some(i) { 1.0 } else { near(i) * 0.5 };
                let color = cv::mix(alpha(cv::SUB, 0.5), cv::TEXT, lit);
                for (j, line) in b.lines.iter().enumerate() {
                    let cy = top + BIG_LINE * k * (j as f32 + 0.5);
                    c.text_mid(&ctx.text, Face::Subtitle, line, col_left, cy, BIG * k, alpha(color, edge(cy, bottom)));
                }
            }
        }
        c.unclip();
        if total > 0.0 {
            let frac = (self.now() / total).clamp(0.0, 1.0) as f32;
            widgets::bar(c, 24.0, c.h() - 82.0, c.w() - 48.0, 6.0, frac, cv::ACCENT);
        }
        let playing = self.playing();
        let mut hints: Vec<(&str, &str)> = Vec::new();
        if !self.entry.tracks.is_empty() {
            hints.push(("A", t(if playing { "pause" } else { "play" })));
        }
        if self.cues.is_empty() {
            hints.push(("UD", t("scroll")));
        } else {
            hints.push(("LR", t("line")));
        }
        if !self.entry.tracks.is_empty() {
            hints.push(("Y", t("listen")));
        }
        hints.push(("X", t("menu")));
        hints.push(("B", t("back")));
        if self.menu.is_none() {
            widgets::hints(ctx, c, &hints);
        }
        if let Some(menu) = &self.menu {
            menu.draw(ctx, c);
        }
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.session.mode = Mode::Read;
        let Some(r) = ctx.progress.get(&self.entry.id) else { return };
        let pos = r.pos.clone();
        let at = pos
            .track
            .as_ref()
            .and_then(|id| self.entry.tracks.iter().position(|tr| self.entry.file_id(&tr.file) == Some(id.as_str())));
        if let Some(index) = at {
            self.start(ctx, index, pos.sec.unwrap_or(0.0), false);
        }
        self.session.pos = pos;
    }

    fn close(&mut self, ctx: &mut Ctx) {
        self.session.close(ctx);
        self.player = None;
    }

    fn hold(&self) -> Hold {
        if self.playing() {
            Hold::Awake
        } else {
            Hold::None
        }
    }
}
