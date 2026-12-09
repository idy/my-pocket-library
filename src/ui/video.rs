//! Watching a video set: the list of its videos, then one full screen, which
//! plays on to the next. Y listens to the sound alone with the screen locking.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::gfx;
use super::input::Button;
use super::playback;
use super::session::Session;
use super::text::Face;
use super::widgets::{self, List};
use raylib_sys::Texture2D;
use shelf::gst::Player;
use shelf::i18n::{clock, t};
use shelf::index::Entry;
use shelf::power::Hold;
use shelf::progress::{Mode, Position};

const OVERLAY: f64 = 3.0;

fn title_of(file: &str) -> String {
    file.rsplit_once('.').map_or(file, |(s, _)| s).to_string()
}

/// The screen for a video set: its list when it holds several.
pub fn open(ctx: &mut Ctx, entry: &Entry) -> Option<Box<dyn Screen>> {
    if entry.videos.len() > 1 {
        let last = ctx.progress.get(&entry.id).and_then(|r| r.pos.track.clone());
        let focus =
            last.and_then(|id| entry.videos.iter().position(|v| entry.file_id(v) == Some(id.as_str()))).unwrap_or(0);
        let mut list = List::new(6);
        list.jump(focus, entry.videos.len());
        return Some(Box::new(Episodes { entry: entry.clone(), list }));
    }
    VideoScreen::open(ctx, entry, 0).map(|v| Box::new(v) as Box<dyn Screen>)
}

pub struct Episodes {
    entry: Entry,
    list: List,
}

impl Screen for Episodes {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        let i = &ctx.input;
        if i.pressed(Button::B) {
            return Nav::Pop;
        }
        let n = self.entry.videos.len();
        self.list.keys(ctx, n);
        self.list.step(ctx.dt, n);
        if ctx.input.pressed(Button::A) {
            if let Some(v) = VideoScreen::open(ctx, &self.entry, self.list.focus) {
                return Nav::Push(Box::new(v));
            }
        }
        if ctx.input.pressed(Button::Y) {
            if let Some(p) = playback::Playback::open(ctx, &self.entry) {
                return Nav::Push(Box::new(p));
            }
        }
        Nav::Stay
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        widgets::title(ctx, c, &self.entry.title.clone(), "");
        let record = ctx.progress.get(&self.entry.id).cloned();
        let (top, row) = (76.0, 58.0);
        let vis_rows = (((c.h() - top - 56.0) / row).floor() as usize).max(4);
        self.list.set_rows(vis_rows);
        let n = self.entry.videos.len();
        let has_scroll = n > vis_rows;
        let (x, mut w) = c.column(860.0, 16.0);
        if has_scroll {
            w -= 10.0;
        }
        let clip_h = (c.h() - 62.0 - 56.0).max(row);
        c.clip(x - 8.0, 62.0, w + 16.0, clip_h);
        let hy = self.list.bar_y(top, row);
        // Pass 1: focus fill + video icons.
        c.fill(x, hy, w, row - 6.0, 16.0, alpha(cv::SURFACE_HI, 0.92));
        let vis = self.list.visible(n);
        let tint = widgets::tint(&self.entry.id);
        for k in vis.clone() {
            let cy = self.list.y(k, top, row) + (row - 6.0) / 2.0;
            widgets::kind_icon(c, shelf::library::Kind::Video, x + 34.0, cy, 32.0, tint);
        }
        // Pass 2: SDF focus ring.
        widgets::focus_ring(ctx, c, x, hy, w, row - 6.0, 16.0, 1.0);
        // Pass 3: all episode titles and timestamps in one font batch.
        for k in vis {
            let v = &self.entry.videos[k];
            let cy = self.list.y(k, top, row) + (row - 6.0) / 2.0;
            let name = title_of(v);
            ctx.text.need(&name);
            let name = ctx.text.fit(Face::Body, &name, 22.0, w - 160.0);
            c.text_mid(&ctx.text, Face::Body, &name, x + 68.0, cy, 22.0, cv::TEXT);
            let id = self.entry.file_id(v);
            if let Some(r) = record.as_ref().filter(|r| r.pos.track.as_deref() == id && id.is_some()) {
                let s = clock(r.pos.sec.unwrap_or(0.0));
                c.text_right(&ctx.text, Face::Body, &s, x + w - 22.0, cy, 20.0, cv::ACCENT_HI);
            }
        }
        c.unclip();
        if has_scroll {
            widgets::scrollbar(c, x + w + 6.0, top, clip_h - 18.0, self.list.scroll_pos(), vis_rows, n, 1.0);
        }
        widgets::hints(ctx, c, &[("A", t("play")), ("Y", t("listen")), ("B", t("back"))]);
    }
}

pub struct VideoScreen {
    entry: Entry,
    session: Session,
    index: usize,
    player: Option<Player>,
    applied_volume: f64,
    texture: Option<Texture2D>,
    overlay_until: f64,
    listening: bool,
}

impl VideoScreen {
    pub fn open(ctx: &mut Ctx, entry: &Entry, index: usize) -> Option<VideoScreen> {
        if let Err(e) = shelf::gst::available() {
            ctx.toast(format!("{} ({e})", t("no_player")));
            return None;
        }
        let session = Session::open(ctx, entry, Mode::Watch);
        let mut v = VideoScreen {
            entry: entry.clone(),
            session,
            index,
            player: None,
            applied_volume: -1.0,
            texture: None,
            overlay_until: ctx.time + OVERLAY,
            listening: false,
        };
        let at = v.saved_position(index);
        v.start(ctx, index, at);
        Some(v)
    }

    fn saved_position(&self, index: usize) -> f64 {
        let id = self.entry.videos.get(index).and_then(|f| self.entry.file_id(f));
        match (&self.session.pos.track, id) {
            (Some(t), Some(id)) if t == id => self.session.pos.sec.unwrap_or(0.0),
            _ => 0.0,
        }
    }

    fn start(&mut self, ctx: &mut Ctx, index: usize, at: f64) {
        self.index = index;
        self.player = None;
        self.applied_volume = -1.0;
        let Some(path) = ctx.entry_path(&self.entry, &self.entry.videos[index]) else { return };
        match Player::open(&path, true, at, true) {
            Ok(p) => self.player = Some(p),
            Err(e) => ctx.toast(format!("{}: {e}", t("cannot_open"))),
        }
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing() && !p.ended())
    }
}

impl Screen for VideoScreen {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        if let Some(p) = &mut self.player {
            p.update();
            if (ctx.player_volume - self.applied_volume).abs() > 1e-3 {
                p.set_volume(ctx.player_volume);
                self.applied_volume = ctx.player_volume;
            }
            if let Some(frame) = p.frame() {
                gfx::update_rgba(&mut self.texture, frame.width as u32, frame.height as u32, &frame.rgba);
            }
            if let Some(e) = p.error().map(str::to_string) {
                ctx.toast(format!("{}: {e}", t("cannot_open")));
                self.player = None;
            } else if p.ended() {
                if self.index + 1 < self.entry.videos.len() {
                    self.start(ctx, self.index + 1, 0.0);
                } else {
                    p.set_playing(false);
                    self.session.finish(ctx);
                    self.overlay_until = ctx.time + OVERLAY;
                }
            }
        }
        if ctx.input.any() {
            self.overlay_until = ctx.time + OVERLAY;
        }
        let i = &ctx.input;
        if i.pressed(Button::B) {
            return Nav::Pop;
        }
        if i.pressed(Button::A) {
            if let Some(p) = &mut self.player {
                let play = !p.playing() || p.ended();
                p.set_playing(play);
            }
        }
        let seek = if i.pressed(Button::Left) {
            -10.0
        } else if i.pressed(Button::Right) {
            10.0
        } else {
            0.0
        };
        if seek != 0.0 {
            if let Some(p) = &mut self.player {
                let at = p.position() + seek;
                p.seek(at);
            }
        }
        let n = self.entry.videos.len();
        if ctx.input.pressed(Button::L) && self.index > 0 {
            self.start(ctx, self.index - 1, 0.0);
        }
        if ctx.input.pressed(Button::R) && self.index + 1 < n {
            self.start(ctx, self.index + 1, 0.0);
        }
        let (sec, dur) = self.player.as_ref().map_or((0.0, None), |p| (p.position(), p.duration()));
        let id = self.entry.file_id(&self.entry.videos[self.index]).map(str::to_string);
        self.session.pos = Position { page: None, track: id, sec: Some(sec) };
        self.session.total = dur;
        let frac = dur.map_or(0.0, |d| (sec / d).clamp(0.0, 1.0));
        self.session.pct = (self.index as f64 + frac) / n as f64;
        let playing = self.playing();
        self.session.tick(ctx, playing);
        if ctx.input.pressed(Button::Y) {
            self.player = None;
            self.session.write(ctx);
            if let Some(p) = playback::Playback::open(ctx, &self.entry) {
                self.listening = true;
                return Nav::Push(Box::new(p));
            }
        }
        Nav::Stay
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        c.fill(0.0, 0.0, c.w(), c.h(), 0.0, cv::BLACK);
        if let Some(tex) = &self.texture {
            c.texture_fit(tex, 0.0, 0.0, c.w(), c.h(), cv::WHITE);
        }
        let playing = self.playing();
        let show = if playing { (((self.overlay_until - ctx.time) / 0.3) as f32).clamp(0.0, 1.0) } else { 1.0 };
        if show > 0.0 {
            let (sec, dur) = self.player.as_ref().map_or((0.0, None), |p| (p.position(), p.duration()));
            c.gradient_v(0.0, 0.0, c.w(), 76.0, alpha(cv::BLACK, 0.78 * show), alpha(cv::BLACK, 0.0));
            c.gradient_v(0.0, c.h() - 130.0, c.w(), 130.0, alpha(cv::BLACK, 0.0), alpha(cv::BLACK, 0.82 * show));
            let name = title_of(&self.entry.videos[self.index]);
            ctx.text.need(&name);
            let name = ctx.text.fit(Face::Bold, &name, 22.0, c.w() - 48.0);
            c.text_mid(&ctx.text, Face::Bold, &name, 24.0, 30.0, 22.0, alpha(cv::TEXT, show));
            let bar_cy = c.h() - 80.0;
            widgets::play_icon(c, 38.0, bar_cy, 24.0, playing, alpha(cv::TEXT, show));
            let times = format!("{} / {}", clock(sec), dur.map_or("--:--".into(), clock));
            let left = c.text_right(&ctx.text, Face::Body, &times, c.w() - 24.0, bar_cy, 20.0, alpha(cv::SUB, show));
            let frac = dur.map_or(0.0, |d| (sec / d) as f32);
            widgets::bar(c, 66.0, bar_cy - 4.0, left - 18.0 - 66.0, 8.0, frac, alpha(cv::ACCENT, show));
            widgets::hints_faded(
                ctx,
                c,
                &[("A", t(if playing { "pause" } else { "play" })), ("Y", t("listen")), ("B", t("back"))],
                show,
            );
        }
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        if !self.listening {
            return;
        }
        self.listening = false;
        if let Some(r) = ctx.progress.get(&self.entry.id) {
            self.session.pos = r.pos.clone();
        }
        let index = self
            .session
            .pos
            .track
            .as_ref()
            .and_then(|id| self.entry.videos.iter().position(|v| self.entry.file_id(v) == Some(id.as_str())))
            .unwrap_or(self.index);
        let at = self.saved_position(index);
        self.session.mode = Mode::Watch;
        self.start(ctx, index, at);
        if let Some(p) = &mut self.player {
            p.set_playing(false);
        }
        self.overlay_until = ctx.time + OVERLAY;
    }

    fn close(&mut self, ctx: &mut Ctx) {
        self.session.close(ctx);
        self.player = None;
        if let Some(tex) = self.texture.take() {
            gfx::unload(tex);
        }
    }

    fn hold(&self) -> Hold {
        if self.playing() {
            Hold::Awake
        } else {
            Hold::None
        }
    }
}
